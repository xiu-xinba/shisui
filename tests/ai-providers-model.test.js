"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const AP = require("../src/ai-providers-model.js");

const FAKE_KEY = ["placeholder", "key"].join("-");

test("normalizeDraft trims fields and strips trailing slashes from base_url", () => {
  const d = AP.normalizeDraft({
    id: "  p-1 ",
    name: " 我的接口 ",
    base_url: " https://api.example.com/v1/// ",
    api_key: ` ${FAKE_KEY} `,
    model: " m1 ",
  });
  assert.deepEqual(d, {
    id: "p-1",
    name: "我的接口",
    base_url: "https://api.example.com/v1",
    api_key: FAKE_KEY,
    model: "m1",
    isNew: false,
  });
  assert.equal(AP.normalizeDraft({}).isNew, true);
});

test("validateDraft requires name and http(s) base_url", () => {
  assert.equal(AP.validateDraft({ name: "", base_url: "" }).ok, false);
  const bad = AP.validateDraft({ name: "A", base_url: "ftp://x" });
  assert.equal(bad.ok, false);
  assert.match(bad.errors.base_url, /http/);
  const ok = AP.validateDraft({ name: "A", base_url: "https://api.example.com/v1" });
  assert.equal(ok.ok, true);
  assert.equal(ok.draft.name, "A");
});

test("hostOf extracts authority without scheme, path or userinfo", () => {
  assert.equal(AP.hostOf("https://opencode.ai/zen/go/v1"), "opencode.ai");
  assert.equal(AP.hostOf("http://user:pass@api.example.com:8080/v1"), "api.example.com:8080");
  assert.equal(AP.hostOf(""), "");
});

test("hasKey only trusts has_key flag or non-empty api_key; key label is masked", () => {
  assert.equal(AP.hasKey({ has_key: true }), true);
  assert.equal(AP.hasKey({ has_key: false, api_key: FAKE_KEY }), false);
  assert.equal(AP.hasKey({ api_key: FAKE_KEY }), true);
  assert.equal(AP.hasKey({ api_key: "" }), false);
  assert.equal(AP.keyLabel({ has_key: false }), "未配置");
  assert.equal(AP.keyLabel({ has_key: true }), "已保存");
  assert.equal(AP.modelLabel({ model: "" }), "未设置模型");
});

test("toView drops api_key and keeps only has_key", () => {
  const view = AP.toView({
    id: "p-1",
    name: "A",
    base_url: "https://a.example.com/v1/",
    model: "m",
    api_key: FAKE_KEY,
    has_key: true,
    updated_at: "2026-11-24T00:00:00Z",
  });
  assert.equal(view.has_key, true);
  assert.equal(Object.prototype.hasOwnProperty.call(view, "api_key"), false);
  assert.equal(view.base_url, "https://a.example.com/v1");
  assert.equal(JSON.stringify(view).includes(FAKE_KEY), false);
});

test("normalizeView repairs invalid active_id to first provider", () => {
  const view = AP.normalizeView({
    active_id: "missing",
    providers: [
      { id: "a", name: "A", has_key: true },
      { id: "b", name: "B", has_key: false },
    ],
  });
  assert.equal(view.active_id, "a");
  assert.equal(view.providers.length, 2);
  assert.deepEqual(AP.normalizeView(null), { active_id: "", providers: [] });
});

test("upsert replaces by id and appends new providers", () => {
  const list = AP.upsert([{ id: "a", name: "A" }], { id: "a", name: "A2" });
  assert.equal(list.length, 1);
  assert.equal(list[0].name, "A2");
  const more = AP.upsert(list, { id: "b", name: "B" });
  assert.deepEqual(more.map((p) => p.id), ["a", "b"]);
  assert.deepEqual(AP.upsert(list, {}), list, "缺少 id 的项应被忽略");
});

test("removeById and nextActiveAfterDelete follow the active fallback rule", () => {
  const list = [{ id: "a" }, { id: "b" }, { id: "c" }];
  assert.deepEqual(AP.removeById(list, "b").map((p) => p.id), ["a", "c"]);
  assert.equal(AP.nextActiveAfterDelete(list, "a", "b"), "a", "删非当前档案不改当前");
  assert.equal(AP.nextActiveAfterDelete(list, "a", "a"), "b", "删当前档案回退到剩余第一个");
  assert.equal(AP.nextActiveAfterDelete([{ id: "a" }], "a", "a"), "", "最后一个删除后为空");
});

test("pickSelection prefers selected, then active, then first", () => {
  const list = [{ id: "a" }, { id: "b" }];
  assert.equal(AP.pickSelection(list, "b", "a"), "b");
  assert.equal(AP.pickSelection(list, "gone", "a"), "a");
  assert.equal(AP.pickSelection(list, "", "gone"), "a");
  assert.equal(AP.pickSelection([], "a", "b"), "");
});

test("activeProvider resolves active id or falls back to first", () => {
  const list = [{ id: "a", name: "A" }, { id: "b", name: "B" }];
  assert.equal(AP.activeProvider(list, "b").id, "b");
  assert.equal(AP.activeProvider(list, "gone").id, "a");
  assert.equal(AP.activeProvider([], "a"), null);
});

test("quick theme only toggles explicit dark/light; system is a settings-only choice", () => {
  assert.equal(AP.quickTheme("dark"), "light");
  assert.equal(AP.quickTheme("light"), "dark");
  assert.equal(AP.quickTheme("system"), "light", "system 未解析时按深色处理");
  assert.equal(AP.themeLabel("system"), "跟随系统");
  assert.match(AP.themeTooltip("light", "light"), /当前：浅色/);
  assert.match(AP.themeTooltip("light", "light"), /切换到深色/);
  assert.match(AP.themeTooltip("system", "dark"), /当前：跟随系统（深色）/);
  assert.match(AP.themeTooltip("system", "dark"), /切换到浅色/);
});

const draftView = AP.normalizeView({
  active_id: "a",
  providers: [
    { id: "a", name: "A", base_url: "https://a.example.com/v1/", model: "model-a", has_key: true },
    { id: "b", name: "B", base_url: "https://b.example.com/v1", model: "model-b", has_key: false },
  ],
});

test("draftFromProvider strips api_key and builds a clean saved draft", () => {
  const draft = AP.draftFromProvider({ ...draftView.providers[0], api_key: FAKE_KEY });
  assert.deepEqual(draft, {
    id: "a",
    name: "A",
    base_url: "https://a.example.com/v1",
    api_key: "",
    model: "model-a",
    isNew: false,
  });
  assert.equal(JSON.stringify(draft).includes(FAKE_KEY), false);
  assert.equal(AP.draftFromProvider(null), null);
});

test("discardDraft reverts edits, drops unsaved drafts, and handles an empty view", () => {
  const selectedSaved = AP.discardDraft(draftView, "b", "a");
  assert.equal(selectedSaved.selectedId, "b", "已保存的选中档案保持不变");
  assert.equal(selectedSaved.dirty, false);
  assert.equal(selectedSaved.draft.name, "B");
  assert.equal(selectedSaved.draft.base_url, "https://b.example.com/v1");
  assert.equal(selectedSaved.draft.api_key, "");
  assert.equal(selectedSaved.draft.isNew, false);

  const unsaved = AP.discardDraft(draftView, "", "a");
  assert.equal(unsaved.selectedId, "a", "未保存新草稿丢弃后回当前档案");
  assert.equal(unsaved.draft.name, "A");
  assert.equal(unsaved.dirty, false);

  assert.deepEqual(AP.discardDraft({ active_id: "", providers: [] }, "", ""), {
    selectedId: "",
    draft: null,
    dirty: false,
  });
});
