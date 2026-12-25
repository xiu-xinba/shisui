"use strict";

/*
 * 前后端命令契约静态互检（T1 + TEST-01 注册闭环）。
 *
 * 数据来源（全部只读；analyzeContract 是纯函数，变异测试只在内存中改字符串）：
 * - src/*.js 里 `inv("...")` / `invFn("...")` / 注入的 `invoke("...")` 字面量；
 * - src-tauri/src/commands.rs 的 `dispatch` 分支（含 `|` 分组）与 `wrapper!` 列表；
 * - src-tauri/src/main.rs 的 `generate_handler!` 注册列表；
 * - src/web-adapter.js 的 demo `HANDLERS` / `UNSUPPORTED` 映射；
 * - tests/contract-allowlist.json 的显式例外；
 * - src/index.html 的脚本加载顺序。
 *
 * 双向闭环：frontend ⊆ dispatch，wrapper ⊆ dispatch，registered ⊆ dispatch ∪ desktop_only，
 * 且 frontend ⊆ registered、wrappers ⊆ registered。忘记注册不报错的旧缺口由内存变异锁定。
 * 只做集合比对，不执行页面、不访问网络、不写磁盘。
 */

const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const assert = require("node:assert/strict");

const root = path.join(__dirname, "..");
const read = (rel) => fs.readFileSync(path.join(root, rel), "utf8");
const uniqueSorted = (values) => [...new Set(values)].sort();

function loadContractSnapshot() {
  const dir = path.join(root, "src");
  const jsTexts = fs
    .readdirSync(dir)
    .filter((name) => name.endsWith(".js"))
    .map((name) => ({ name, text: fs.readFileSync(path.join(dir, name), "utf8") }));
  return {
    jsTexts,
    commandsText: read("src-tauri/src/commands.rs"),
    mainText: read("src-tauri/src/main.rs"),
    adapterText: read("src/web-adapter.js"),
    htmlText: read("src/index.html"),
    allowlist: JSON.parse(read("tests/contract-allowlist.json")),
  };
}

function skipQuoted(text, start) {
  const quote = text[start];
  let i = start + 1;
  while (i < text.length) {
    if (text[i] === "\\") {
      i += 2;
      continue;
    }
    if (text[i] === quote) return i + 1;
    i += 1;
  }
  return text.length;
}

/** 小型 JS 状态机：字符串/模板保持原样，注释字符替换为空格（保留换行与行号）。 */
/** 粗略但够用的 JS 正则字面量起点判断（基于上一个有效字符/关键字）。 */
function isRegexStart(text, slashIndex) {
  let p = slashIndex - 1;
  while (p >= 0 && /\s/.test(text[p])) p -= 1;
  if (p < 0) return true;
  const prev = text[p];
  if ("([{,;:=!?&|+-*%^~<>".includes(prev)) return true;
  if (/[A-Za-z0-9_$]/.test(prev)) {
    let s = p;
    while (s >= 0 && /[A-Za-z0-9_$]/.test(text[s])) s -= 1;
    const word = text.slice(s + 1, p + 1);
    return ["return", "case", "throw", "typeof", "void", "delete", "in", "of", "new", "else", "do", "yield", "await"].includes(word);
  }
  return false;
}

/** 从 slashIndex 的 / 开始跳到 flags 之后；不是合法正则（未闭合/跨行）返回 -1。 */
function regexLiteralEnd(text, slashIndex) {
  let i = slashIndex + 1;
  let inClass = false;
  while (i < text.length) {
    const c = text[i];
    if (c === "\\") {
      i += 2;
      continue;
    }
    if (c === "[") {
      inClass = true;
      i += 1;
      continue;
    }
    if (c === "]") {
      inClass = false;
      i += 1;
      continue;
    }
    if (c === "/" && !inClass) {
      i += 1;
      while (i < text.length && /[A-Za-z]/.test(text[i])) i += 1;
      return i;
    }
    if (c === "\n" || c === "\r") return -1;
    i += 1;
  }
  return -1;
}

function stripJsComments(text) {
  const out = text.split("");
  const stack = [{ kind: "code", depth: null }];
  let i = 0;
  while (i < text.length) {
    const top = stack[stack.length - 1];
    const ch = text[i];
    const next = text[i + 1];
    if (top.kind === "code") {
      if (ch === "/" && next === "/") {
        out[i] = " ";
        out[i + 1] = " ";
        i += 2;
        while (i < text.length && text[i] !== "\n" && text[i] !== "\r") {
          out[i] = " ";
          i += 1;
        }
        continue;
      }
      if (ch === "/" && next === "*") {
        out[i] = " ";
        out[i + 1] = " ";
        i += 2;
        while (i < text.length) {
          if (text[i] === "*" && text[i + 1] === "/") {
            out[i] = " ";
            out[i + 1] = " ";
            i += 2;
            break;
          }
          if (text[i] !== "\n" && text[i] !== "\r") out[i] = " ";
          i += 1;
        }
        continue;
      }
      if (ch === "/" && next !== "/" && next !== "*" && isRegexStart(text, i)) {
        const end = regexLiteralEnd(text, i);
        if (end > i) {
          i = end;
          continue;
        }
      }
      if (ch === '"' || ch === "'") {
        stack.push({ kind: "string", quote: ch });
        i += 1;
        continue;
      }
      if (ch === "`") {
        stack.push({ kind: "template" });
        i += 1;
        continue;
      }
      if (ch === "{") {
        if (top.depth !== null) top.depth += 1;
        i += 1;
        continue;
      }
      if (ch === "}") {
        if (top.depth !== null) {
          if (top.depth === 0) stack.pop();
          else top.depth -= 1;
        }
        i += 1;
        continue;
      }
      i += 1;
      continue;
    }
    if (top.kind === "string") {
      if (ch === "\\") {
        i += 2;
        continue;
      }
      if (ch === top.quote) stack.pop();
      i += 1;
      continue;
    }
    if (top.kind === "template") {
      if (ch === "\\") {
        i += 2;
        continue;
      }
      if (ch === "`") {
        stack.pop();
        i += 1;
        continue;
      }
      if (ch === "$" && next === "{") {
        stack.push({ kind: "code", depth: 0 });
        i += 2;
        continue;
      }
      i += 1;
      continue;
    }
  }
  return out.join("");
}

/** 只保留可执行代码字符；字符串/模板（插值表达式除外）替换为空格，用于查找调用点。 */
function maskJsNonCode(text) {
  const out = text.split("");
  const stack = [{ kind: "code", depth: null }];
  let i = 0;
  while (i < text.length) {
    const top = stack[stack.length - 1];
    const ch = text[i];
    const next = text[i + 1];
    if (top.kind === "code") {
      if (ch === "/" && isRegexStart(text, i)) {
        const end = regexLiteralEnd(text, i);
        if (end > i) {
          for (let k = i; k < end; k += 1) {
            if (text[k] !== "\n" && text[k] !== "\r") out[k] = " ";
          }
          i = end;
          continue;
        }
      }
      if (ch === '"' || ch === "'") {
        out[i] = " ";
        stack.push({ kind: "string", quote: ch });
        i += 1;
        continue;
      }
      if (ch === "`") {
        out[i] = " ";
        stack.push({ kind: "template" });
        i += 1;
        continue;
      }
      if (ch === "{") {
        if (top.depth !== null) top.depth += 1;
        i += 1;
        continue;
      }
      if (ch === "}") {
        if (top.depth !== null) {
          if (top.depth === 0) {
            out[i] = " ";
            stack.pop();
          } else {
            top.depth -= 1;
          }
        }
        i += 1;
        continue;
      }
      i += 1;
      continue;
    }
    if (top.kind === "string") {
      out[i] = " ";
      if (ch === "\\") {
        if (i + 1 < text.length) out[i + 1] = " ";
        i += 2;
        continue;
      }
      if (ch === top.quote) stack.pop();
      i += 1;
      continue;
    }
    out[i] = " ";
    if (ch === "\\") {
      if (i + 1 < text.length) out[i + 1] = " ";
      i += 2;
      continue;
    }
    if (ch === "`") {
      stack.pop();
      i += 1;
      continue;
    }
    if (ch === "$" && next === "{") {
      out[i + 1] = " ";
      stack.push({ kind: "code", depth: 0 });
      i += 2;
      continue;
    }
    i += 1;
  }
  return out.join("");
}

/** Rust 注释剥离：保留字符串/字符字面量与 raw string 内容；注释字符换空格保留换行。 */
function stripRustComments(text) {
  const out = text.split("");
  let state = "code";
  let i = 0;
  while (i < text.length) {
    const ch = text[i];
    const next = text[i + 1];
    if (state === "code") {
      if (ch === "/" && next === "/") {
        out[i] = " ";
        out[i + 1] = " ";
        i += 2;
        state = "line";
        continue;
      }
      if (ch === "/" && next === "*") {
        out[i] = " ";
        out[i + 1] = " ";
        i += 2;
        state = "block";
        continue;
      }
      if (ch === '"') {
        state = "string";
        i += 1;
        continue;
      }
      if (ch === "r") {
        let j = i + 1;
        let hashes = 0;
        while (text[j] === "#") {
          hashes += 1;
          j += 1;
        }
        if (text[j] === '"') {
          const closing = '"' + "#".repeat(hashes);
          const end = text.indexOf(closing, j + 1);
          i = end >= 0 ? end + closing.length : text.length;
          continue;
        }
      }
      if (ch === "'") {
        if (text[i + 1] === "\\" && i + 3 < text.length && text[i + 3] === "'") {
          i += 4;
          continue;
        }
        if (i + 2 < text.length && text[i + 2] === "'") {
          i += 3;
          continue;
        }
      }
      i += 1;
      continue;
    }
    if (state === "line") {
      if (ch === "\n" || ch === "\r") {
        state = "code";
        i += 1;
        continue;
      }
      out[i] = " ";
      i += 1;
      continue;
    }
    if (state === "block") {
      if (ch === "*" && next === "/") {
        out[i] = " ";
        out[i + 1] = " ";
        i += 2;
        state = "code";
        continue;
      }
      if (ch !== "\n" && ch !== "\r") out[i] = " ";
      i += 1;
      continue;
    }
    if (state === "string") {
      if (ch === "\\") {
        i += 2;
        continue;
      }
      if (ch === '"') state = "code";
      i += 1;
      continue;
    }
  }
  return out.join("");
}

function extractInlineScripts(htmlText) {
  const out = [];
  const re = /<script(?![^>]*\bsrc\s*=)[^>]*>([\s\S]*?)<\/script>/gi;
  let index = 0;
  for (const m of htmlText.matchAll(re)) {
    index += 1;
    if (m[1].trim()) out.push({ name: "index.html#inline-script-" + index, text: m[1] });
  }
  return out;
}

/** 只放已知"把 (cmd,args) 原样转发"的包装点；不放宽命令名或允许业务调用变成动态。 */
const DYNAMIC_FORWARD_ALLOWLIST = [
  { file: "app.js", pattern: /const\s+inv\s*=\s*\(cmd,\s*args\)\s*=>\s*window\.ShisuiBridge\.invoke\(cmd,\s*args\)/g },
  { file: "app.js", pattern: /invoke:\s*\(cmd,\s*args\)\s*=>\s*inv\(cmd,\s*args\)/g },
  { file: "update-ui.js", pattern: /\(cmd,\s*args\)\s*=>\s*inv\(cmd,\s*args\)/g },
];

function lineOf(text, index) {
  return text.slice(0, index).split(/\r?\n/).length;
}

function scanFrontend(jsTexts) {
  const names = [];
  const unresolved = [];
  for (const { name, text } of jsTexts) {
    const code = stripJsComments(text);
    const masked = maskJsNonCode(code);
    const allowedRanges = [];
    for (const rule of DYNAMIC_FORWARD_ALLOWLIST) {
      if (rule.file !== name) continue;
      for (const m of code.matchAll(rule.pattern)) {
        allowedRanges.push([m.index, m.index + m[0].length]);
      }
    }
    let i = 0;
    while (i < masked.length) {
      const ch = masked[i];
      if (!/[A-Za-z_$]/.test(ch)) {
        i += 1;
        continue;
      }
      let j = i + 1;
      while (j < masked.length && /[A-Za-z0-9_$]/.test(masked[j])) j += 1;
      const word = masked.slice(i, j);
      if (word !== "inv" && word !== "invFn" && word !== "invoke") {
        i = j;
        continue;
      }
      let prev = i - 1;
      while (prev >= 0 && /\s/.test(masked[prev])) prev -= 1;
      if (prev >= 0 && masked[prev] === ".") {
        if (word !== "invoke" || name === "bridge.js" || name === "web-adapter.js") {
          i = j;
          continue;
        }
      }
      let wordStart = prev;
      while (wordStart >= 0 && /[A-Za-z0-9_$]/.test(masked[wordStart])) wordStart -= 1;
      if (masked.slice(wordStart + 1, prev + 1) === "function") {
        i = j;
        continue;
      }
      let open = j;
      while (open < masked.length && /\s/.test(code[open])) open += 1;
      if (code[open] !== "(") {
        i = j;
        continue;
      }
      let arg = open + 1;
      while (arg < code.length && /\s/.test(code[arg])) arg += 1;
      const argCh = code[arg];
      let literal = null;
      let reason = null;
      if (argCh === '"') {
        let k = arg + 1;
        let value = "";
        let closed = false;
        while (k < code.length) {
          const c = code[k];
          if (c === "\\") {
            value += code[k + 1] ?? "";
            k += 2;
            continue;
          }
          if (c === '"') {
            closed = true;
            break;
          }
          value += c;
          k += 1;
        }
        if (!closed) {
          reason = "unterminated double-quoted command literal";
        } else {
          let q = k + 1;
          while (q < code.length && /\s/.test(code[q])) q += 1;
          if (code[q] === "," || code[q] === ")") literal = value;
          else reason = "first argument is not a plain double-quoted literal";
        }
      } else {
        reason = "first argument is not a double-quoted command literal";
      }
      const allowed = allowedRanges.some(([start, end]) => i >= start && i < end);
      if (literal !== null) {
        if (/^[a-z0-9_]+$/.test(literal)) names.push(literal);
        else unresolved.push(name + ":" + lineOf(code, i) + ": " + word + '("' + literal + '")' + " 命令名格式非法");
      } else if (!allowed) {
        const snippet = code.slice(i, Math.min(code.length, open + 48)).replace(/\s+/g, " ");
        unresolved.push(name + ":" + lineOf(code, i) + ": " + snippet + "（" + reason + "）");
      }
      i = j;
    }
  }
  return { commands: uniqueSorted(names), unresolved };
}

function extractDispatchCommandsRaw(commandsText) {
  const text = stripRustComments(commandsText);
  const start = text.indexOf("pub async fn dispatch");
  const end = text.indexOf('other => Err(format!("未知命令', start);
  assert.ok(start >= 0, "commands.rs: 找不到 dispatch 函数");
  assert.ok(end > start, "commands.rs: dispatch 的兜底分支结构变化，需同步更新本测试");
  const names = [];
  // 把跨行的 `| "cmd"` 续行并回上一行，才能完整匹配分组分支（如 unsupported 的 17 条）。
  const body = text.slice(start, end).replace(/\n\s*\|/g, " | ");
  for (const line of body.split(/\r?\n/)) {
    const arm = line.match(/^\s*((?:"[a-z0-9_]+"\s*\|\s*)*"[a-z0-9_]+")\s*=>/);
    if (!arm) continue;
    for (const m of arm[1].matchAll(/"([a-z0-9_]+)"/g)) names.push(m[1]);
  }
  return names;
}

function extractWrapperCommands(commandsText) {
  const text = stripRustComments(commandsText);
  return uniqueSorted(
    [...text.matchAll(/wrapper(?:_snake)?!\(\s*([a-z0-9_]+)/g)].map((m) => m[1])
  );
}

function extractRegisteredCommands(mainText) {
  const text = stripRustComments(mainText);
  const start = text.indexOf("tauri::generate_handler![");
  const end = text.indexOf("])", start);
  assert.ok(start >= 0 && end > start, "main.rs: generate_handler! 结构变化");
  return uniqueSorted(
    text
      .slice(start, end)
      .split(/[,\n]/)
      .map((token) => token.trim())
      .filter(Boolean)
      .map((token) => token.split("::").pop())
      .filter((token) => /^[a-z0-9_]+$/.test(token))
  );
}

/** 用花括号/方括号配对与引号状态解析对象顶层键，不依赖缩进宽度。 */
function extractObjectKeys(source, constName) {
  const text = stripJsComments(source);
  const marker = "const " + constName + " = {";
  const start = text.indexOf(marker);
  assert.ok(start >= 0, "web-adapter.js: 找不到 " + constName + " 映射");
  let i = start + marker.length;
  let depth = 1;
  let atKey = true;
  const keys = [];
  while (i < text.length && depth > 0) {
    const ch = text[i];
    if (/\s/.test(ch)) {
      i += 1;
      continue;
    }
    if (ch === '"' || ch === "'" || ch === "`") {
      i = skipQuoted(text, i);
      atKey = false;
      continue;
    }
    if (ch === "{") {
      depth += 1;
      atKey = false;
      i += 1;
      continue;
    }
    if (ch === "}") {
      depth -= 1;
      i += 1;
      continue;
    }
    if (ch === "," && depth === 1) {
      atKey = true;
      i += 1;
      continue;
    }
    if (depth === 1 && atKey && /[A-Za-z_$]/.test(ch)) {
      let j = i + 1;
      while (j < text.length && /[A-Za-z0-9_$]/.test(text[j])) j += 1;
      const key = text.slice(i, j);
      let k = j;
      while (k < text.length && /\s/.test(text[k])) k += 1;
      if (text[k] === ":") {
        keys.push(key);
        i = k + 1;
        atKey = false;
        continue;
      }
    }
    atKey = false;
    i += 1;
  }
  assert.ok(depth === 0, "web-adapter.js: " + constName + " 映射花括号未配对");
  return uniqueSorted(keys);
}

const SCRIPT_ORDER = [
  "vendor/echarts.min.js",
  "holdings-model.js",
  "research-model.js",
  "view-guard.js",
  "ai-providers-model.js",
  "web-import-model.js",
  "web-fixtures.js",
  "web-adapter.js",
  "bridge.js",
  "advisor-model.js",
  "layout-model.js",
  "app.js",
  "update-ui.js",
];

function extractScriptOrder() {
  return [...read("src/index.html").matchAll(/<script src="([^"]+)"><\/script>/g)].map((m) => m[1]);
}

/**
 * 纯契约分析：不读文件、不写文件、不访问网络。
 * 所有读取发生在 loadContractSnapshot；变异测试复制快照并在内存中替换文本。
 */
function analyzeContract({ jsTexts, commandsText, mainText, adapterText, htmlText, allowlist }) {
  const scanned = scanFrontend([...jsTexts, ...extractInlineScripts(htmlText || "")]);
  const frontend = scanned.commands;
  const unresolvedInvocations = scanned.unresolved;
  const wrappers = extractWrapperCommands(commandsText);
  const dispatchRaw = extractDispatchCommandsRaw(commandsText);
  const dispatch = uniqueSorted(dispatchRaw);
  const registered = extractRegisteredCommands(mainText);
  const handlers = extractObjectKeys(adapterText, "HANDLERS");
  const unsupported = extractObjectKeys(adapterText, "UNSUPPORTED");

  const desktopOnly = new Set(allowlist.desktop_only || []);
  const frontendAllowed = new Set(allowlist.frontend_unregistered_allowed || []);
  const wrapperAllowed = new Set(allowlist.wrapper_unregistered_allowed || []);
  const demoAllowed = new Set(allowlist.demo_gaps_allowed || []);

  const seen = new Set();
  const duplicateSet = new Set();
  for (const cmd of dispatchRaw) {
    if (seen.has(cmd)) duplicateSet.add(cmd);
    seen.add(cmd);
  }

  return {
    frontend,
    wrappers,
    dispatchRaw,
    dispatch,
    registered,
    handlers,
    unsupported,
    duplicates: [...duplicateSet].sort(),
    errors: {
      unresolvedInvocations,
      frontendMissingDispatch: frontend.filter((cmd) => !dispatch.includes(cmd)),
      wrapperMissingDispatch: wrappers.filter((cmd) => !dispatch.includes(cmd)),
      registeredMissingDispatch: registered.filter(
        (cmd) => !dispatch.includes(cmd) && !desktopOnly.has(cmd)
      ),
      frontendMissingRegistered: frontend.filter(
        (cmd) => !registered.includes(cmd) && !frontendAllowed.has(cmd)
      ),
      wrapperMissingRegistered: wrappers.filter(
        (cmd) => !registered.includes(cmd) && !wrapperAllowed.has(cmd)
      ),
      demoGaps: frontend.filter(
        (cmd) =>
          !handlers.includes(cmd) && !unsupported.includes(cmd) && !demoAllowed.has(cmd)
      ),
      handlerUnsupportedOverlap: handlers.filter((cmd) => unsupported.includes(cmd)),
      demoUnknown: [...handlers, ...unsupported].filter(
        (cmd) => !dispatch.includes(cmd) && !desktopOnly.has(cmd)
      ),
    },
    stale: {
      desktop_only: [...desktopOnly].filter((cmd) => !registered.includes(cmd)),
      frontend_unregistered_allowed: [...frontendAllowed].filter(
        (cmd) => !frontend.includes(cmd) || registered.includes(cmd)
      ),
      wrapper_unregistered_allowed: [...wrapperAllowed].filter(
        (cmd) => !wrappers.includes(cmd) || registered.includes(cmd)
      ),
      demo_gaps_allowed: [...demoAllowed].filter((cmd) => !frontend.includes(cmd)),
    },
  };
}

const SNAPSHOT = loadContractSnapshot();
const analysis = analyzeContract(SNAPSHOT);

test("前端调用的命令都能在 dispatch 中找到实现", () => {
  assert.ok(analysis.frontend.length >= 50, `前端命令数量异常（可能扫描失效）：${analysis.frontend.length}`);
  assert.deepEqual(
    analysis.errors.frontendMissingDispatch,
    [],
    `前端调用但 dispatch 缺失：${analysis.errors.frontendMissingDispatch.join(", ")}`
  );
});

test("wrapper! 生成的 Tauri 命令都在 dispatch 中", () => {
  assert.ok(analysis.wrappers.length >= 30, `wrapper! 数量异常（可能扫描失效）：${analysis.wrappers.length}`);
  assert.deepEqual(
    analysis.errors.wrapperMissingDispatch,
    [],
    `wrapper! 存在但 dispatch 缺失：${analysis.errors.wrapperMissingDispatch.join(", ")}`
  );
});

test("generate_handler 注册的命令都在 dispatch 中（allowlist 只放桌面专有）", () => {
  assert.deepEqual(
    analysis.errors.registeredMissingDispatch,
    [],
    `Tauri 注册但 dispatch 缺失且未列入 allowlist：${analysis.errors.registeredMissingDispatch.join(", ")}`
  );
  assert.deepEqual(
    analysis.stale.desktop_only,
    [],
    `contract-allowlist.json 的 desktop_only 有过期条目：${analysis.stale.desktop_only.join(", ")}`
  );
});

test("新增注册闭环：前端与 wrapper 命令都必须在 generate_handler 注册", () => {
  assert.ok(analysis.frontend.length >= 50, `前端命令数量异常：${analysis.frontend.length}`);
  assert.ok(analysis.wrappers.length >= 30, `wrapper! 数量异常：${analysis.wrappers.length}`);
  assert.deepEqual(
    analysis.errors.frontendMissingRegistered,
    [],
    `前端调用但 Tauri 未注册：${analysis.errors.frontendMissingRegistered.join(", ")}`
  );
  assert.deepEqual(
    analysis.errors.wrapperMissingRegistered,
    [],
    `wrapper! 生成但 Tauri 未注册：${analysis.errors.wrapperMissingRegistered.join(", ")}`
  );
  assert.deepEqual(analysis.stale.frontend_unregistered_allowed, []);
  assert.deepEqual(analysis.stale.wrapper_unregistered_allowed, []);
});

test("前端命令都有 demo 处理器或显式 unsupported", () => {
  assert.deepEqual(
    analysis.errors.demoGaps,
    [],
    `前端调用但 demo 既无处理器也未声明 unsupported：${analysis.errors.demoGaps.join(", ")}`
  );
  assert.deepEqual(
    analysis.stale.demo_gaps_allowed,
    [],
    `contract-allowlist.json 的 demo_gaps_allowed 有过期条目：${analysis.stale.demo_gaps_allowed.join(", ")}`
  );
});

test("demo 的 HANDLERS 与 UNSUPPORTED 不重叠，且都是真实命令", () => {
  assert.deepEqual(
    analysis.errors.handlerUnsupportedOverlap,
    [],
    `同一命令同时出现在 HANDLERS 与 UNSUPPORTED：${analysis.errors.handlerUnsupportedOverlap.join(", ")}`
  );
  assert.deepEqual(
    analysis.errors.demoUnknown,
    [],
    `demo 引用了不存在的命令：${analysis.errors.demoUnknown.join(", ")}`
  );
});

test("投顾多词参数 Tauri 命令统一声明 snake_case 契约，避免桌面 IPC 缺失 camelCase 键", () => {
  const mainText = stripRustComments(read("src-tauri/src/main.rs"));
  const commandsText = stripRustComments(read("src-tauri/src/commands.rs"));
  for (const fnName of [
    "install_advisor_engine",
    "import_advisor_engine_local",
    "uninstall_advisor_engine",
  ]) {
    const re = new RegExp(`#\\[tauri::command\\(\\s*rename_all\\s*=\\s*"snake_case"\\s*\\)\\]\\s*async\\s+fn\\s+${fnName}\\b`);
    assert.match(mainText, re, `main.rs ${fnName} 必须声明 #[tauri::command(rename_all = "snake_case")]`);
  }
  for (const fnName of [
    "check_advisor_engine_update",
    "stop_advisor_engine",
    "restart_advisor_engine",
    "generate_advisor_daily_report",
    "list_advisor_sessions",
    "get_advisor_session_messages",
    "send_advisor_message",
    "cancel_advisor_run",
    "delete_advisor_session",
  ]) {
    const re = new RegExp(`wrapper_snake!\\(\\s*${fnName}\\b`);
    assert.match(commandsText, re, `commands.rs ${fnName} 必须通过 wrapper_snake! 导出以匹配前端 snake_case 参数`);
  }
});

test("dispatch 没有重复的命令分支", () => {
  assert.deepEqual(
    analysis.duplicates,
    [],
    `dispatch 存在重复分支：${analysis.duplicates.join(", ")}`
  );
});

test("前端不存在无法静态解析的动态 invoke 调用", () => {
  assert.deepEqual(
    analysis.errors.unresolvedInvocations,
    [],
    `存在未解析的动态 invoke：${analysis.errors.unresolvedInvocations.join(", ")}`
  );
});

test("index.html 的脚本加载顺序固定", () => {
  assert.deepEqual(extractScriptOrder(), SCRIPT_ORDER);
});

test("未注册命令的 allowlist 不能掩盖已经注册的命令", () => {
  const overAllowed = analyzeContract({
    ...SNAPSHOT,
    allowlist: {
      ...SNAPSHOT.allowlist,
      frontend_unregistered_allowed: ["get_etf_metrics"],
      wrapper_unregistered_allowed: ["get_etf_metrics"],
    },
  });
  assert.deepEqual(
    overAllowed.stale.frontend_unregistered_allowed,
    ["get_etf_metrics"],
    "已注册却仍列入 frontend_unregistered_allowed 的条目必须报过期"
  );
  assert.deepEqual(
    overAllowed.stale.wrapper_unregistered_allowed,
    ["get_etf_metrics"],
    "已注册却仍列入 wrapper_unregistered_allowed 的条目必须报过期"
  );
});

test("registration closure rejects a removed generate_handler entry in memory", () => {
  const removed = SNAPSHOT.mainText.replace(/^\s*commands::get_etf_metrics,\s*$/m, "");
  assert.notEqual(removed, SNAPSHOT.mainText, "mutation fixture must remove the real registration line");
  const result = analyzeContract({ ...SNAPSHOT, mainText: removed });
  assert.ok(result.errors.frontendMissingRegistered.includes("get_etf_metrics"));
  assert.ok(result.errors.wrapperMissingRegistered.includes("get_etf_metrics"));
  const allowed = analyzeContract({
    ...SNAPSHOT,
    mainText: removed,
    allowlist: {
      ...SNAPSHOT.allowlist,
      frontend_unregistered_allowed: ["get_etf_metrics"],
      wrapper_unregistered_allowed: ["get_etf_metrics"],
    },
  });
  assert.deepEqual(allowed.errors.frontendMissingRegistered, []);
  assert.deepEqual(allowed.errors.wrapperMissingRegistered, []);
  assert.deepEqual(allowed.stale.frontend_unregistered_allowed, []);
  assert.deepEqual(allowed.stale.wrapper_unregistered_allowed, []);
});

test("a fake frontend invocation is caught in memory without touching the repository", () => {
  const fakeJs = SNAPSHOT.jsTexts.map((file, index) =>
    index === 0 ? { ...file, text: `${file.text}\ninv("contract_fake_command");\n` } : file
  );
  const result = analyzeContract({ ...SNAPSHOT, jsTexts: fakeJs });
  assert.ok(result.frontend.includes("contract_fake_command"));
  assert.ok(result.errors.frontendMissingDispatch.includes("contract_fake_command"));
  assert.ok(result.errors.frontendMissingRegistered.includes("contract_fake_command"));
});

test("CONTRACT-02 scanner ignores JS comments and string/template contents", () => {
  const fake = [
    '/* invoke("fake_block_comment") */',
    '// inv("fake_line_comment")',
    'const a = "inv(\\"fake_string\\")";',
    "const b = `inv(\"fake_template\")`;",
    'inv("get_etf_metrics");',
  ].join("\n");
  const result = analyzeContract({
    ...SNAPSHOT,
    jsTexts: [...SNAPSHOT.jsTexts, { name: "scanner-fixture.js", text: fake }],
  });
  assert.ok(result.frontend.includes("get_etf_metrics"));
  for (const phantom of ["fake_block_comment", "fake_line_comment", "fake_string", "fake_template"]) {
    assert.equal(result.frontend.includes(phantom), false, `${phantom} 不得成为真实命令`);
  }
  assert.deepEqual(result.errors.unresolvedInvocations, []);
});

test("CONTRACT-02 scanner rejects non-literal/dynamic invocation forms", () => {
  const bad = [
    'inv(cmdName);',
    'invFn(dynamicArgs);',
    'inv("get_etf_metrics" + suffix);',
    "inv('get_etf_metrics');",
    "invoke(`get_etf_metrics`);",
  ].join("\n");
  const result = analyzeContract({
    ...SNAPSHOT,
    jsTexts: [...SNAPSHOT.jsTexts, { name: "bad-invocations.js", text: bad }],
  });
  assert.ok(Array.isArray(result.errors.unresolvedInvocations));
  assert.ok(result.errors.unresolvedInvocations.length >= 5, JSON.stringify(result.errors.unresolvedInvocations));
  assert.ok(result.errors.unresolvedInvocations.every((entry) => entry.includes("bad-invocations.js")));
});

test("CONTRACT-02 object key extraction survives indentation changes", () => {
  const source = [
    "const HANDLERS = {",
    "  // comment: fake_comment_key",
    "  get_etf_metrics: () => ({ nested: 1 }),",
    "    alpha: () => ({}),",
    "};",
    "const UNSUPPORTED = {};",
  ].join("\n");
  assert.deepEqual(extractObjectKeys(source, "HANDLERS"), ["alpha", "get_etf_metrics"]);
});

test("CONTRACT-02 commented-out Rust registration is not counted as registered", () => {
  const commented = SNAPSHOT.mainText.replace(
    /^(\s*)commands::get_etf_metrics,/m,
    "$1// commands::get_etf_metrics,"
  );
  assert.notEqual(commented, SNAPSHOT.mainText);
  const result = analyzeContract({ ...SNAPSHOT, mainText: commented });
  assert.ok(result.errors.frontendMissingRegistered.includes("get_etf_metrics"));
  assert.ok(result.errors.wrapperMissingRegistered.includes("get_etf_metrics"));
});

test("CONTRACT-02 scans inline script from index.html snapshot", () => {
  const htmlWithInline = SNAPSHOT.htmlText.replace(
    "</body>",
    '<script>inv("contract_inline_fake");</script>\n</body>'
  );
  assert.notEqual(htmlWithInline, SNAPSHOT.htmlText);
  const result = analyzeContract({ ...SNAPSHOT, htmlText: htmlWithInline });
  assert.ok(result.errors.frontendMissingDispatch.includes("contract_inline_fake"));
  assert.ok(result.errors.frontendMissingRegistered.includes("contract_inline_fake"));
});
