"use strict";

/**
 * 拾穗（Shisui）独立私人投顾插件 — OpenCode / 兼容只读工具宿主入口。
 *
 * 严格只读契约：
 * - 仅读取环境变量 SHISUI_ADVISOR_CONTEXT_FILE（或构造参数）指向的隔离只读 context.json；
 * - 绝不直接访问 %APPDATA%\ashare-quant\shisui.db 或 holdings.json，不执行任何文件写入或 shell 命令；
 * - 单文件读取上限 2 MiB，解析失败一律安全降级返回结构化错误 JSON。
 */

const fs = require("node:fs");
const path = require("node:path");

const MAX_CONTEXT_BYTES = 2 * 1024 * 1024;

function readContextSafe(contextPath) {
  const target = String(contextPath || process.env.SHISUI_ADVISOR_CONTEXT_FILE || "").trim();
  if (!target) {
    return { ok: false, error: "未配置拾穗只读上下文文件路径（SHISUI_ADVISOR_CONTEXT_FILE）" };
  }
  const resolved = path.resolve(target);
  let stat;
  try {
    stat = fs.lstatSync(resolved);
  } catch (e) {
    return { ok: false, error: `无法读取上下文文件元信息：${e.code || e.message}` };
  }
  if (!stat.isFile() || stat.isSymbolicLink()) {
    return { ok: false, error: "上下文路径必须是普通只读文件，拒绝符号链接或目录" };
  }
  if (stat.size > MAX_CONTEXT_BYTES) {
    return { ok: false, error: `上下文文件过大，超过 2 MiB 安全上限（${stat.size} B）` };
  }
  try {
    const raw = fs.readFileSync(resolved, "utf8");
    const parsed = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object") {
      return { ok: false, error: "上下文 JSON 顶层结构无效" };
    }
    return { ok: true, data: parsed };
  } catch (e) {
    return { ok: false, error: `读取或解析上下文 JSON 失败：${e.message}` };
  }
}

function makeReadOnlyTool(description, extractFn, contextPath) {
  return {
    description,
    args: {},
    async execute() {
      const res = readContextSafe(contextPath);
      if (!res.ok) return JSON.stringify(res);
      try {
        const out = extractFn(res.data);
        return JSON.stringify(out == null ? {} : out);
      } catch (e) {
        return JSON.stringify({ ok: false, error: `提取上下文分段失败：${e.message}` });
      }
    },
  };
}

function createShisuiAdvisorTools(contextPath) {
  return {
    shisui_get_full_context: makeReadOnlyTool(
      "一次性批量读取拾穗完整只读上下文（脱敏持仓、客观市场快照、既有算法辅助参考、投资者画像与风格、近 5 期历史摘要与纪律承诺）",
      (ctx) => {
        const facts = (ctx && ctx.objective_facts) || {};
        const leg = (ctx && ctx.legacy_algo_references) || {};
        return {
          portfolio: {
            share_absolute_amounts: Boolean(facts.share_absolute_amounts),
            portfolio: Array.isArray(facts.portfolio) ? facts.portfolio : [],
            portfolio_summary: facts.portfolio_summary || null,
          },
          market: facts.market || {},
          legacy_signals: Object.assign({ advisory_only: true }, leg),
          investor_profile: (ctx && ctx.user_context) || {},
          history: {
            history_briefs: Array.isArray(facts.history_briefs) ? facts.history_briefs : [],
            discipline_commitments: facts.discipline_commitments || {},
          },
        };
      },
      contextPath
    ),
    shisui_get_portfolio: makeReadOnlyTool(
      "读取拾穗本地脱敏持仓快照（代码、名称、权重占比、收益率及集中度；若未授权透露绝对金额则不含金额与份额）",
      (ctx) => {
        const facts = (ctx && ctx.objective_facts) || {};
        return {
          share_absolute_amounts: Boolean(facts.share_absolute_amounts),
          portfolio: Array.isArray(facts.portfolio) ? facts.portfolio : [],
          portfolio_summary: facts.portfolio_summary || null,
        };
      },
      contextPath
    ),
    shisui_get_market_facts: makeReadOnlyTool(
      "读取拾穗本地客观市场快照（核心行情日、宽基指数涨跌、两市成交额、国债收益率、两融与每项日期/缺失状态）",
      (ctx) => ((ctx && ctx.objective_facts && ctx.objective_facts.market) || {}),
      contextPath
    ),
    shisui_get_legacy_signals: makeReadOnlyTool(
      "读取拾穗内置既有算法的辅助参考读数（市场温度、PE 分位、股债差、持仓技术语气、罗盘与海外摘要；明确标注 advisory_only 仅供参考，应结合联网新信息独立判断）",
      (ctx) => {
        const leg = (ctx && ctx.legacy_algo_references) || {};
        return Object.assign({ advisory_only: true }, leg);
      },
      contextPath
    ),
    shisui_get_history_briefs: makeReadOnlyTool(
      "读取最近 5 期拾穗历史每日研判摘要与用户 4 项投资纪律承诺，支撑跨日连续复盘",
      (ctx) => {
        const facts = (ctx && ctx.objective_facts) || {};
        return {
          history_briefs: Array.isArray(facts.history_briefs) ? facts.history_briefs : [],
          discipline_commitments: facts.discipline_commitments || {},
        };
      },
      contextPath
    ),
    shisui_get_investor_profile: makeReadOnlyTool(
      "读取当前投资者画像（经验层级、风险偏好、投资周期与补充约束）及所选顾问风格规范",
      (ctx) => ((ctx && ctx.user_context) || {}),
      contextPath
    ),
  };
}

/** OpenCode 插件标准入口：挂载 5 个只读工具，零写盘、零命令执行。 */
async function ShisuiAdvisorPlugin() {
  return {
    tool: createShisuiAdvisorTools(process.env.SHISUI_ADVISOR_CONTEXT_FILE),
  };
}

ShisuiAdvisorPlugin.createShisuiAdvisorTools = createShisuiAdvisorTools;
ShisuiAdvisorPlugin.default = ShisuiAdvisorPlugin;
module.exports = ShisuiAdvisorPlugin;
