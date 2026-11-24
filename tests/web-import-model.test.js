"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const WI = require("../src/web-import-model.js");

const GB18030_TSV_HEX = [
  "d6a4c8afb4fac2eb09d6a4c8afc3fbb3c609b9c9c6b1d3e0b6ee09b3c9b1bebcdb0a",
  "35313033303009bba6c9ee333030455446093130303009332e393030",
].join("");

function bytesOf(hex) {
  return Uint8Array.from(hex.match(/.{2}/g).map((pair) => parseInt(pair, 16)));
}

function arrayBufferOf(buffer) {
  return buffer.buffer.slice(buffer.byteOffset, buffer.byteOffset + buffer.byteLength);
}

function utf16leBytes(text) {
  return Buffer.concat([Buffer.from([0xff, 0xfe]), Buffer.from(text, "utf16le")]);
}

test("UTF-8 tab file parses holdings and keeps source/as_of", () => {
  const text = "证券代码\t证券名称\t股票余额\t可用余额\t成本价\t市价\n" +
    "510300\t沪深300ETF\t1,000\t800\t3.900\t4.000\n" +
    "159915\t创业板ETF\t1200\t1200\t5.600\t6.000";
  const parsed = WI.parse(text, { source: "table.xls", asOf: "2026-11-18" });
  assert.equal(parsed.rows.length, 2);
  assert.equal(parsed.skipped, 0);
  assert.deepEqual(parsed.rows[0], {
    code: "510300",
    name: "沪深300ETF",
    cost: 3.9,
    shares: 1000,
    source: "table.xls",
    as_of: "2026-11-18",
  });
  assert.equal(parsed.rows[1].shares, 1200);
});

test("GB18030 bytes decode and parse", () => {
  const text = WI.decodeBytes(arrayBufferOf(bytesOf(GB18030_TSV_HEX)));
  const parsed = WI.parse(text, { source: "gb.csv" });
  assert.equal(parsed.rows.length, 1);
  assert.equal(parsed.rows[0].code, "510300");
  assert.equal(parsed.rows[0].name, "沪深300ETF");
  assert.equal(parsed.rows[0].shares, 1000);
});

test("UTF-16LE BOM decodes; UTF-8 BOM is stripped", () => {
  const text = "证券代码\t证券名称\t股票余额\t成本价\n510300\t沪深300ETF\t1000\t3.900";
  const decoded = WI.decodeBytes(arrayBufferOf(utf16leBytes(text)));
  assert.equal(WI.parse(decoded, { source: "u16.xls" }).rows[0].cost, 3.9);

  const bom = Buffer.concat([Buffer.from([0xef, 0xbb, 0xbf]), Buffer.from(text, "utf8")]);
  const parsed = WI.parse(WI.decodeBytes(arrayBufferOf(bom)), { source: "bom.csv" });
  assert.equal(parsed.rows[0].shares, 1000);
});

test("ZIP and OLE binaries are rejected with Excel guidance", () => {
  const zip = Uint8Array.from([0x50, 0x4b, 0x03, 0x04, 0x14, 0x00]);
  assert.throws(() => WI.decodeBytes(arrayBufferOf(Buffer.from(zip))), /ZIP 格式的 Excel/);
  const ole = Uint8Array.from([0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1]);
  assert.throws(() => WI.decodeBytes(arrayBufferOf(Buffer.from(ole))), /二进制 Excel/);
});

test("empty file and oversized file are rejected before decoding", () => {
  assert.throws(() => WI.decodeBytes(new ArrayBuffer(0)), /为空/);
  const huge = new Uint8Array(WI.MAX_FILE_BYTES + 1);
  assert.throws(() => WI.decodeBytes(huge.buffer), /过大/);
});

test("bare 买入成本 header is ambiguous and rejected", () => {
  const text = "证券代码\t证券名称\t股票余额\t买入成本\n510300\tETF\t1000\t3.900";
  assert.throws(
    () => WI.parse(text, { source: "table.xls" }),
    (error) => String(error).includes("无法区分") && String(error).includes("买入成本")
  );
});

test("bare 成本 header is also ambiguous and rejected", () => {
  const text = "证券代码\t证券名称\t股票余额\t成本\n510300\tETF\t1000\t3.900";
  assert.throws(
    () => WI.parse(text, { source: "table.xls" }),
    (error) => String(error).includes("无法区分") && String(error).includes("成本")
  );
});

test("summary rows are skipped and counted", () => {
  const text = "证券代码\t证券名称\t股票余额\t成本价\n" +
    "510300\t沪深300ETF\t1000\t3.900\n" +
    "\t合计\t1000\t4.000";
  const parsed = WI.parse(text, { source: "table.xls" });
  assert.equal(parsed.rows.length, 1);
  assert.equal(parsed.skipped, 1);
  assert.deepEqual(parsed.skippedDetail, ["第 3 行：合计行"]);
});

test("negative and parenthesized costs are preserved", () => {
  const text = "证券代码\t证券名称\t股票余额\t成本价\n" +
    "510300\t负成本\t1000\t-0.500\n" +
    "159915\t括号负数\t800\t(0.250)";
  const parsed = WI.parse(text, { source: "table.xls" });
  assert.equal(parsed.rows.length, 2);
  assert.equal(parsed.rows[0].cost, -0.5);
  assert.equal(parsed.rows[1].cost, -0.25);
});

test("empty shares never become zero; the row is skipped", () => {
  assert.equal(WI.parseNumber(""), null);
  assert.equal(WI.parseNumber("   "), null);
  const text = "证券代码\t证券名称\t股票余额\t成本价\n510300\t空份额\t\t3.900\n";
  const parsed = WI.parse(text, { source: "table.xls" });
  assert.equal(parsed.rows.length, 0);
  assert.equal(parsed.skipped, 1);
  assert.match(parsed.skippedDetail[0], /份额/);
});

test("short rows are padded with empty cells; missing cost is skipped", () => {
  const text = "证券代码\t证券名称\t股票余额\t成本价\n510300\t沪深300ETF\t1000";
  const parsed = WI.parse(text, { source: "table.xls" });
  assert.equal(parsed.rows.length, 0);
  assert.equal(parsed.skipped, 1);
  assert.match(parsed.skippedDetail[0], /成本价/);
});

test("cost amount column divides by shares", () => {
  const text = "证券代码\t证券名称\t股票余额\t成本金额\n" +
    "510300\tETF\t1000\t3900\n" +
    "159915\t创业板\t500\t2,650.00";
  const parsed = WI.parse(text, { source: "table.xls" });
  assert.equal(parsed.rows[0].cost, 3.9);
  assert.equal(parsed.rows[1].cost, 5.3);
});

test("semicolon delimiter wins when it is the header's most used", () => {
  const text = "证券代码;证券名称;股票余额;成本价\n510300;\"沪深,300ETF\";\"1,000\";3.900";
  const parsed = WI.parse(text, { source: "table.csv" });
  assert.equal(parsed.rows.length, 1);
  assert.equal(parsed.rows[0].name, "沪深,300ETF");
  assert.equal(parsed.rows[0].shares, 1000);
});

test("header may follow metadata lines within the first 20 rows", () => {
  const text = "同花顺导出\n数据日期：2026-11-18\n\n证券代码\t证券名称\t股票余额\t成本价\n510300\tETF\t1000\t3.900";
  const asOf = WI.contentDate(text);
  const parsed = WI.parse(text, { source: "table.xls", asOf });
  assert.equal(asOf, "2026-11-18");
  assert.equal(parsed.rows.length, 1);
  assert.equal(parsed.rows[0].as_of, "2026-11-18");
});

test("content date only comes from snapshot labels, never first-buy dates", () => {
  assert.equal(WI.contentDate("数据日期：2026-11-18"), "2026-11-18");
  assert.equal(WI.contentDate("截至 20261118 收盘"), "2026-11-18");
  assert.equal(WI.contentDate("快照日期：2026-11-18 00:00:00"), "2026-11-18");
  assert.equal(WI.contentDate("首次买入日期：20260120"), null);
  assert.equal(WI.contentDate("数据日期：未披露，首次买入日期：20260120"), null);
  assert.equal(WI.contentDate("数据日期：202611180"), null);
  assert.equal(WI.contentDate("数据日期：2026-11-180"), null);
  assert.equal(WI.contentDate("数据日期：2026-02-31"), null);
  assert.equal(WI.contentDate("数据日期：2026-11-18Tgarbage"), null);
});

test("future content date shapes do not fall through to later labels", () => {
  const text = "数据日期：2026-11-180\n数据日期：2026-11-18\n";
  assert.equal(WI.contentDate(text), null);
});

test("quoted delimiters and doubled quotes survive", () => {
  const text = "证券代码,证券名称,股票余额,成本价\n159915,\"创业板\"\"50\",\"1,000\",2.500";
  const parsed = WI.parse(text, { source: "table.csv" });
  assert.equal(parsed.rows[0].name, '创业板"50');
  assert.equal(parsed.rows[0].shares, 1000);
  assert.equal(parsed.rows[0].cost, 2.5);
});

test("unclosed quote row is skipped with its line number", () => {
  const text = "证券代码\t证券名称\t股票余额\t成本价\n510300\t\"未闭合\t1000\t3.900";
  const parsed = WI.parse(text, { source: "table.xls" });
  assert.equal(parsed.rows.length, 0);
  assert.match(parsed.skippedDetail[0], /第 2 行：引号未闭合/);
});

test("codes with exchange suffix are normalized; non-six-digit codes are skipped", () => {
  const text = "证券代码\t证券名称\t股票余额\t成本价\n" +
    "510300.SH\t沪市\t1000\t3.900\n" +
    "ABC123\t坏代码\t1000\t3.900";
  const parsed = WI.parse(text, { source: "table.xls" });
  assert.equal(parsed.rows.length, 1);
  assert.equal(parsed.rows[0].code, "510300");
  assert.equal(parsed.skipped, 1);
});
