/* 网页预览的券商持仓文件解析：字节解码 + 纯文本解析，无 DOM、无 localStorage。
   规则以 src-tauri/src/core/holdings_import.rs 为准（分隔符、表头映射、成本价/金额、
   合计行、负成本、内容日期）；浏览器挂 window.ShisuiWebImport，Node 下 module.exports。
   与桌面端的唯一差异：列数不足的行按表头补空后再判定（任务书要求），其余校验一致。 */
(function (root, factory) {
  "use strict";
  const api = factory();
  if (typeof module === "object" && module.exports) module.exports = api;
  if (root) root.ShisuiWebImport = api;
})(typeof window !== "undefined" ? window : null, function () {
  "use strict";

  const MAX_FILE_BYTES = 5 * 1024 * 1024;
  const DELIMITERS = ["\t", ",", ";"];
  const CONTENT_DATE_LABELS = ["数据日期", "截至", "快照日期", "持仓日期"];
  const NUMERIC_RE = /^[+-]?(\d+(\.\d*)?|\.\d+)([eE][+-]?\d+)?$/;
  const SUMMARY_WORDS = ["合计", "总计", "小计"];

  function byteLength(input) {
    if (input == null) return 0;
    if (input instanceof ArrayBuffer) return input.byteLength;
    if (ArrayBuffer.isView(input)) return input.byteLength;
    if (Array.isArray(input)) return input.length;
    return Number(input.byteLength) || 0;
  }

  function toBytes(input) {
    if (input instanceof Uint8Array) return input;
    if (input instanceof ArrayBuffer) return new Uint8Array(input);
    if (ArrayBuffer.isView(input)) return new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
    if (Array.isArray(input)) return Uint8Array.from(input);
    throw "持仓文件内容无法读取";
  }

  function trimBom(text) {
    return String(text).replace(/^\uFEFF+/, "");
  }

  function decodeWith(label, bytes, fatal) {
    return new TextDecoder(label, { fatal: fatal === true }).decode(bytes);
  }

  function startsWithBytes(bytes, prefix) {
    if (bytes.length < prefix.length) return false;
    for (let i = 0; i < prefix.length; i++) {
      if (bytes[i] !== prefix[i]) return false;
    }
    return true;
  }

  /** 按桌面端顺序解码：UTF-8 BOM → UTF-16LE/BE BOM → 严格 UTF-8 → GB18030。
      ZIP/OLE 直接报 Excel 提示，不把二进制当文本硬解。 */
  function decodeBytes(input) {
    const bytes = toBytes(input);
    if (bytes.length === 0) throw "持仓文件为空";
    if (bytes.length > MAX_FILE_BYTES) {
      throw `持仓文件过大（${bytes.length} 字节），最大支持 ${MAX_FILE_BYTES} 字节`;
    }
    if (startsWithBytes(bytes, [0xef, 0xbb, 0xbf])) {
      return trimBom(decodeWith("utf-8", bytes.subarray(3), false));
    }
    if (startsWithBytes(bytes, [0xff, 0xfe])) {
      try {
        return trimBom(decodeWith("utf-16le", bytes.subarray(2), true));
      } catch (e) {
        throw "持仓文件包含无法解码的字符";
      }
    }
    if (startsWithBytes(bytes, [0xfe, 0xff])) {
      try {
        return trimBom(decodeWith("utf-16be", bytes.subarray(2), true));
      } catch (e) {
        throw "持仓文件包含无法解码的字符";
      }
    }
    if (startsWithBytes(bytes, [0x50, 0x4b, 0x03, 0x04])) {
      throw "这是 ZIP 格式的 Excel 文件，当前版本暂不支持；请导出为制表符文本或截图识别。";
    }
    if (startsWithBytes(bytes, [0xd0, 0xcf, 0x11, 0xe0])) {
      throw "这是二进制 Excel 文件，当前版本暂不支持；请导出为制表符文本或截图识别。";
    }
    try {
      return trimBom(decodeWith("utf-8", bytes, true));
    } catch (e) {
      // 继续尝试 GB18030（同花顺等旧导出）。
    }
    try {
      return trimBom(decodeWith("gb18030", bytes, true));
    } catch (e) {
      throw "持仓文件编码无法识别；请用 UTF-8 或 GB18030 导出";
    }
  }

  function normalizeHeader(value) {
    return String(value ?? "")
      .trim()
      .replace(/^\uFEFF/, "")
      .replace(/\s+/g, "")
      .toLowerCase();
  }

  /** 列名 → 语义。顺序与 Rust column_kind 一致：金额先于单价，泛称「成本」判歧义。 */
  function columnKind(header) {
    const key = normalizeHeader(header);
    if (!key) return null;
    if (key.includes("证券代码") || key.includes("股票代码") || key === "代码") return "code";
    if (key.includes("证券名称") || key.includes("股票名称") || key === "名称") return "name";
    if (key.includes("成本金额")) return "cost_amount";
    if (key.includes("成本价") || key.includes("摊薄成本") || key.includes("买入均价")) return "cost_price";
    if (key.includes("买入成本") || key.includes("持仓成本") || key.includes("成本")) return "ambiguous_cost";
    if (
      key.includes("股票余额") ||
      key.includes("持仓数量") ||
      key.includes("持有数量") ||
      key.includes("持股数量") ||
      key.includes("持仓份额") ||
      key.includes("持有份额") ||
      key.includes("基金份额")
    ) {
      return "shares";
    }
    if (key.includes("可用余额") || key.includes("可用数量") || key.includes("可用份额")) return "shares_fallback";
    return null;
  }

  function normalizeCode(value) {
    return String(value ?? "")
      .trim()
      .replace(/^["']+|["']+$/g, "")
      .trim()
      .split(/[.：:]/)[0]
      .trim();
  }

  /** 数字解析：去空白与千分位；括号负数；空串/非数字返回 null（绝不落成 0）。 */
  function parseNumber(value) {
    const cleaned = String(value ?? "").replace(/[\s,，]/g, "");
    if (!cleaned) return null;
    const negativeParentheses = cleaned.length >= 2 && cleaned.startsWith("(") && cleaned.endsWith(")");
    const body = negativeParentheses ? cleaned.slice(1, -1) : cleaned;
    if (!NUMERIC_RE.test(body)) return null;
    const parsed = Number(body);
    if (!Number.isFinite(parsed)) return null;
    return negativeParentheses ? -Math.abs(parsed) : parsed;
  }

  /** 引号感知切分：`""` 转义；分隔符在引号内不生效。 */
  function splitDelimited(line, delimiter) {
    const fields = [];
    let current = "";
    let inQuotes = false;
    const text = String(line ?? "");
    for (let i = 0; i < text.length; i++) {
      const ch = text[i];
      if (inQuotes) {
        if (ch === '"') {
          if (text[i + 1] === '"') {
            current += '"';
            i += 1;
          } else {
            inQuotes = false;
          }
        } else {
          current += ch;
        }
      } else if (ch === '"') {
        inQuotes = true;
      } else if (ch === delimiter) {
        fields.push(current);
        current = "";
      } else {
        current += ch;
      }
    }
    fields.push(current);
    return fields;
  }

  function scanHeaderRow(cells) {
    const map = { code: null, name: null, price: null, amount: null, shares: null };
    let fallback = null;
    let ambiguous = null;
    let thinPrice = null;
    let dilutedPrice = null;
    cells.forEach((cell, col) => {
      switch (columnKind(cell)) {
        case "code":
          if (map.code === null) map.code = col;
          break;
        case "name":
          if (map.name === null) map.name = col;
          break;
        case "cost_price":
          if (normalizeHeader(cell).includes("摊薄")) {
            if (dilutedPrice === null) dilutedPrice = col;
          } else if (thinPrice === null) {
            thinPrice = col;
          }
          break;
        case "cost_amount":
          if (map.amount === null) map.amount = col;
          break;
        case "ambiguous_cost":
          if (!ambiguous) ambiguous = { col, name: String(cell).trim() };
          break;
        case "shares":
          if (map.shares === null) map.shares = col;
          break;
        case "shares_fallback":
          if (fallback === null) fallback = col;
          break;
        default:
          break;
      }
    });
    map.shares = map.shares === null ? fallback : map.shares;
    map.price = dilutedPrice === null ? thinPrice : dilutedPrice;
    return { map, ambiguous };
  }

  /** 表头行实际使用最多的分隔符优先；并列时按 tab/逗号/分号顺序。 */
  function delimiterOrder(line) {
    return DELIMITERS.map((delimiter, index) => {
      let count = 0;
      for (const ch of line) if (ch === delimiter) count += 1;
      return { delimiter, index, count };
    })
      .sort((a, b) => b.count - a.count || a.index - b.index)
      .map((item) => item.delimiter);
  }

  function validYmd(year, month, day) {
    if (!Number.isInteger(year) || !Number.isInteger(month) || !Number.isInteger(day)) return false;
    if (month < 1 || month > 12 || day < 1) return false;
    const leap = (year % 4 === 0 && year % 100 !== 0) || year % 400 === 0;
    const days = [31, leap ? 29 : 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    return day <= days[month - 1];
  }

  function isoFromParts(year, month, day) {
    const pad = (n, width) => String(n).padStart(width, "0");
    return `${pad(year, 4)}-${pad(month, 2)}-${pad(day, 2)}`;
  }

  function parseYmd(raw) {
    const text = String(raw ?? "").trim();
    let match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(text);
    if (match) {
      const year = Number(match[1]);
      const month = Number(match[2]);
      const day = Number(match[3]);
      return validYmd(year, month, day) ? isoFromParts(year, month, day) : null;
    }
    match = /^(\d{4})(\d{2})(\d{2})$/.exec(text);
    if (match) {
      const year = Number(match[1]);
      const month = Number(match[2]);
      const day = Number(match[3]);
      return validYmd(year, month, day) ? isoFromParts(year, month, day) : null;
    }
    return null;
  }

  /** 只认与快照类标签紧邻的 8 位 / YYYY-MM-DD 日期；「首次买入日期」不算。 */
  function contentDate(text) {
    const lines = String(text ?? "").split(/\r?\n/);
    const limit = Math.min(lines.length, 30);
    for (let i = 0; i < limit; i++) {
      const trimmed = lines[i].trim();
      if (!trimmed) continue;
      let labelPos = -1;
      let label = "";
      for (const candidate of CONTENT_DATE_LABELS) {
        const pos = trimmed.indexOf(candidate);
        if (pos >= 0 && (labelPos < 0 || pos < labelPos)) {
          labelPos = pos;
          label = candidate;
        }
      }
      if (labelPos < 0) continue;
      let after = trimmed.slice(labelPos + label.length);
      after = after.replace(/^[\s:：,，;；=\t]+/, "");
      if (!after || after.startsWith("未知") || after.startsWith("未提供") || after.startsWith("未披露")) {
        continue;
      }
      const startsIso = after.length >= 10 && after[4] === "-";
      const starts8 = after.length >= 8 && /^\d{8}/.test(after);
      if (!startsIso && !starts8) {
        if (after.length >= 5 && after[4] === "-") return null;
        continue;
      }
      if (starts8 && after.length > 8 && /\d/.test(after[8])) return null;
      if (startsIso) {
        if (after.length > 10 && /\d/.test(after[10])) return null;
        const tail = after.slice(10);
        if (tail.startsWith("T") || tail.startsWith(" ")) {
          const ok = /^T\d{2}:\d{2}:\d{2}$/.test(tail) || /^ \d{2}:\d{2}:\d{2}$/.test(tail);
          return ok ? parseYmd(after.slice(0, 10)) : null;
        }
      }
      const dateHead = starts8 ? after.slice(0, 8) : after.slice(0, 10);
      const parsed = parseYmd(dateHead);
      if (parsed) return parsed;
      if (starts8) return null;
      // ISO 日期可带中文尾注；T/空格开头的时间后缀必须完整（上面已返回）。
      return null;
    }
    return null;
  }

  function isSummaryRow(cells, code, name) {
    const joined = `${cells.join(" ")} ${code} ${name}`;
    return SUMMARY_WORDS.some((word) => joined.includes(word));
  }

  /**
   * 解析持仓文本。
   * options: { source, asOf }
   * 返回 { rows, skipped, skippedDetail }；空成本/空份额的行计入 skipped，不会写成 0。
   */
  function parse(text, options = {}) {
    const source = options && options.source ? String(options.source) : null;
    const asOf = options && options.asOf ? String(options.asOf).trim() || null : null;
    const rawLines = String(text ?? "").split(/\r?\n/);
    const lines = [];
    rawLines.forEach((line, index) => {
      if (line.trim()) lines.push({ lineNo: index, line });
    });
    if (!lines.length) throw "持仓文件没有有效内容";

    // ---------- 1. 定位表头行，并用该行实际最多的分隔符 ----------
    let header = null;
    const scanLimit = Math.min(lines.length, 20);
    for (let index = 0; index < scanLimit; index++) {
      const { line } = lines[index];
      for (const delimiter of delimiterOrder(line)) {
        const cells = splitDelimited(line, delimiter);
        const scan = scanHeaderRow(cells);
        if (scan.map.code === null || scan.map.shares === null) continue;
        const costReady = scan.map.price !== null || scan.map.amount !== null;
        if (costReady) {
          header = { index, delimiter, cells, scan };
          break;
        }
        if (!header) {
          header = { index, delimiter, cells, scan, ambiguousOnly: true };
        }
      }
      if (header && !header.ambiguousOnly) break;
    }

    if (!header) {
      throw "未识别到持仓表头；请确认包含「代码 / 名称 / 成本价 / 股票余额」等列。";
    }
    const scan = header.scan;
    if (scan.map.price === null && scan.map.amount === null) {
      if (scan.ambiguous) {
        throw `表头第 ${scan.ambiguous.col + 1} 列「${scan.ambiguous.name}」无法区分是成本单价还是成本金额；请用券商软件导出包含「成本价」（或「摊薄成本价」/「成本金额」）的持仓表后再导入。`;
      }
      throw "未识别到成本列；请确认导出的持仓表包含「成本价 / 摊薄成本价 / 成本金额」列。";
    }

    const usingAmount = scan.map.price === null;
    const headerCols = header.cells.length;
    const rows = [];
    let skipped = 0;
    const skippedDetail = [];
    const pushSkip = (reason) => {
      skipped += 1;
      if (skippedDetail.length < 5) skippedDetail.push(reason);
      else if (skippedDetail.length === 5) skippedDetail.push("……其余跳过原因已省略");
    };

    // ---------- 2. 用同一分隔符解析数据行 ----------
    for (let index = header.index + 1; index < lines.length; index++) {
      const { lineNo, line } = lines[index];
      const rowNo = lineNo + 1;
      if ((line.match(/"/g) || []).length % 2 === 1) {
        pushSkip(`第 ${rowNo} 行：引号未闭合，无法按分隔符解析`);
        continue;
      }
      let cells = splitDelimited(line, header.delimiter);
      if (cells.length > headerCols) {
        pushSkip(`第 ${rowNo} 行：${cells.length} 列，与表头 ${headerCols} 列不符`);
        continue;
      }
      if (cells.length < headerCols) {
        // 任务书：行列数不足补空；缺失的成本/份额会按空值判定，不会被当成 0。
        cells = cells.concat(Array(headerCols - cells.length).fill(""));
      }
      const cell = (col) => (col === null || cells[col] == null ? "" : String(cells[col]));
      const rawCode = cell(scan.map.code);
      const code = normalizeCode(rawCode);
      const name = cell(scan.map.name);
      const sharesRaw = cell(scan.map.shares);
      const shares = parseNumber(sharesRaw);

      if (isSummaryRow(cells, code, name)) {
        pushSkip(`第 ${rowNo} 行：合计行`);
        continue;
      }
      if (!code) {
        pushSkip(`第 ${rowNo} 行：代码为空`);
        continue;
      }
      if (!/^\d{6}$/.test(code)) {
        pushSkip(`第 ${rowNo} 行：代码「${code}」不是 6 位数字`);
        continue;
      }
      if (shares === null) {
        pushSkip(`第 ${rowNo} 行：份额「${sharesRaw}」不是数字`);
        continue;
      }
      if (!(shares > 0)) {
        pushSkip(`第 ${rowNo} 行：份额无效（${sharesRaw}）`);
        continue;
      }

      let cost;
      if (usingAmount) {
        const amountRaw = cell(scan.map.amount);
        const amount = parseNumber(amountRaw);
        if (amount === null) {
          pushSkip(`第 ${rowNo} 行：成本金额缺失`);
          continue;
        }
        cost = amount / shares;
      } else {
        const priceRaw = cell(scan.map.price);
        const price = parseNumber(priceRaw);
        if (price === null) {
          pushSkip(`第 ${rowNo} 行：成本价「${priceRaw}」无效`);
          continue;
        }
        cost = price;
      }

      rows.push({
        code,
        name: String(name).trim(),
        cost,
        shares,
        source,
        as_of: asOf,
      });
    }

    return { rows, skipped, skippedDetail };
  }

  return {
    MAX_FILE_BYTES,
    decodeBytes,
    contentDate,
    parse,
    splitDelimited,
    parseNumber,
    columnKind,
    normalizeCode,
    parseYmd,
  };
});
