(function () {
  const API = {};
  const fmtSize = (n) => {
    const num = Number(n);
    if (!Number.isFinite(num) || num <= 0) return "";
    if (num >= 1024 * 1024) return (num / 1024 / 1024).toFixed(1) + " MB";
    if (num >= 1024) return Math.round(num / 1024) + " KB";
    return num + " B";
  };
  const ESC_MAP = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };
  const escText = (s) => {
    const text = String(s ?? "");
    if (typeof esc === "function") return esc(text);
    return text.replace(/[&<>"']/g, (ch) => ESC_MAP[ch]);
  };
  function clampPercent(percent) {
    if (percent == null || (typeof percent === "string" && percent.trim() === "") || typeof percent === "boolean") {
      return null;
    }
    const n = Number(percent);
    if (!Number.isFinite(n)) return null;
    return Math.max(0, Math.min(100, n));
  }
  const notesList = (text) => {
    const lines = String(text || "").split(/\r?\n/).map((s) => s.trim()).filter(Boolean);
    if (!lines.length) return '<li class="muted">此版本没有附加说明。</li>';
    return lines.map((line) => {
      const clean = line.replace(/^[-*•]\s*/, "");
      return "<li>" + escText(clean) + "</li>";
    }).join("");
  };
  const sourceLine = (info) => info && info.source ? '<details class="update-details"><summary>更新来源与校验</summary><div class="update-detail-body"><div>清单：' + escText(info.source) + "</div><div>安装包：" + escText(info.file || "—") + "</div><div>签名与 SHA-256 在安装前校验</div></div></details>" : "";

  // 展示中的 A 与 prepare 实际可装的 B 是否同一份更新：版本/文件/大小（有 SHA 时也比）。
  // check_update 的展示信息没有 sha256，prepare 才有；reconfirm 后 shown 携带 sha256，必须严格比对。
  function updateIdentityOf(source) {
    const s = source || {};
    const version = String(s.version ?? s.latest ?? "").trim();
    const file = String(s.file ?? "").trim();
    const size = Number.isFinite(Number(s.size)) && Number(s.size) > 0 ? Number(s.size) : null;
    const sha = String(s.sha256 ?? s.sha ?? "").trim().toLowerCase();
    return { version, file, size, sha, reconfirmed: Boolean(s.reconfirmed) };
  }

  function updateIdentityDiffers(shown, prepared) {
    const a = updateIdentityOf(shown);
    const b = updateIdentityOf(prepared);
    if (!b.version) return true;
    if (a.version !== b.version) return true;
    if ((a.file || b.file) && a.file !== b.file) return true;
    if ((a.size != null || b.size != null) && a.size !== b.size) return true;
    if (a.reconfirmed && (!a.sha || !b.sha || a.sha !== b.sha)) return true;
    if (a.sha && b.sha && a.sha !== b.sha) return true;
    return false;
  }

  /**
   * 构造更新流程控制器（生产逻辑与 Node 并发状态机测试共用）。
   * 通过单调递增的 updateInstallSeq 守卫所有异步分支与 15 秒定时器，防止取消后重装竞态。
   */
  function createUpdateController(deps = {}) {
    const getState = () => deps.state || (typeof state !== "undefined" ? state : null);
    const getDoc = () => deps.document || (typeof document !== "undefined" ? document : null);
    const getSheetToken = typeof deps.getSheetToken === "function"
      ? deps.getSheetToken
      : () => (typeof updateSheetRun !== "undefined" ? updateSheetRun : 0);
    const invFn = deps.inv || ((cmd, args) => inv(cmd, args));
    const confirmFn = deps.confirm || ((msg) => confirm(msg));
    const requestCloseSheetFn = deps.requestCloseSheet || (() => {
      if (typeof requestCloseSheet === "function") return requestCloseSheet();
      return undefined;
    });
    const syncUpdateBadgeFn = deps.syncUpdateBadge || (() => {
      if (typeof syncUpdateBadge === "function") syncUpdateBadge();
    });
    const syncAboutUpdateFn = deps.syncAboutUpdate || (() => {
      if (typeof syncAboutUpdate === "function") syncAboutUpdate();
    });
    const setTimeoutFn = deps.setTimeout || setTimeout;
    const clearTimeoutFn = deps.clearTimeout || clearTimeout;
    const getStorage = () => deps.sessionStorage || (typeof sessionStorage !== "undefined" ? sessionStorage : null);
    const rafFn = deps.requestAnimationFrame || ((fn) => {
      if (typeof requestAnimationFrame === "function") return requestAnimationFrame(fn);
      return setTimeoutFn(fn, 0);
    });

    let updateInstallSeq = 0;
    let doneTimer = null;

    function clearDoneTimer() {
      if (doneTimer != null) {
        clearTimeoutFn(doneTimer);
        doneTimer = null;
      }
    }

    // 四步更新流程条。
    function flowHtml(info) {
      const st = getState();
      const phase = st ? st.updatePhase : "";
      const step = phase === "installing" ? 4 : phase === "verifying" ? 3 : phase === "done" ? 5 : info?.available ? 2 : 1;
      return '<ol class="update-steps-bar" aria-label="更新步骤">' + ["检查", "确认版本", "校验", "安装"].map((label, i) => {
        const stepState = i + 1 < step ? "done" : i + 1 === step ? "current" : "next";
        return '<li data-state="' + stepState + '">' + (i + 1) + " " + label + "</li>";
      }).join("") + "</ol>";
    }

    function renderAvailable(body, info, token, errorHtml) {
      const size = fmtSize(info.size);
      body.innerHTML = flowHtml(info) + '<div class="update-hero">' +
        '<div class="update-mark" aria-hidden="true">↑</div>' +
        '<div class="update-hero-copy"><div class="update-kicker">软件更新</div><h2>拾穗 v' + escText(info.latest) + '</h2>' +
        '<p>当前 v' + escText(info.current) + ' · 本地更新包' + (size ? ' · ' + size : '') + '</p></div>' +
        '<span class="update-pill">可安装</span></div>' +
        '<div class="update-flow"><div class="update-version old"><small>当前</small><b>v' + escText(info.current) + '</b></div>' +
        '<div class="update-arrow" aria-hidden="true">→</div>' +
        '<div class="update-version new"><small>更新到</small><b>v' + escText(info.latest) + '</b></div>' +
        '<div class="update-size">' + (size ? size : "本机包") + '</div></div>' +
        errorHtml +
        '<div class="update-notes"><div class="update-notes-head"><b>本次更新</b><span>安装后自动重启</span></div><ul>' + notesList(info.notes) + '</ul></div>' +
        '<div class="update-hint">更新包已在本机，点击后先校验再启动安装；安装时会出现「' + escText("拾穗 安装") + '」进度窗口，显示文件展开日志，完成或取消都无需其他操作。不会上传持仓或设置。</div>' +
        sourceLine(info) +
        '<div class="settings-status" id="update-sheet-status" role="status" aria-live="polite" aria-atomic="true"></div>' +
        '<div class="sheet-actions"><button class="btn btn-ghost" id="update-later">稍后</button><span class="spacer"></span>' +
        '<button class="btn btn-primary update-primary" id="update-install">安装并重启</button></div>';
      bind(token);
    }

    function renderIdle(body, info, token, errorHtml) {
      const last = info && info.last_result;
      const failed = last && (last.status === "failed" || last.status === "running");
      body.innerHTML = flowHtml(info) + '<div class="update-hero small"><div class="update-mark ok" aria-hidden="true">✓</div>' +
        '<div class="update-hero-copy"><div class="update-kicker">软件更新</div><h2>' + (failed ? "上次更新未完成" : "已是最新版本") + '</h2>' +
        '<p>当前 v' + escText(info?.current || "—") + (failed && last?.message ? ' · ' + escText(last.message) : '') + '</p></div></div>' +
        errorHtml + sourceLine(info) +
        '<div class="settings-status" id="update-sheet-status" role="status" aria-live="polite"></div>' +
        '<div class="sheet-actions"><button class="btn btn-ghost" id="update-open-dir">打开更新目录</button>' +
        '<button class="btn btn-ghost" id="update-recheck">重新检查</button><span class="spacer"></span>' +
        '<button class="btn btn-primary" id="update-close">关闭</button></div>';
      bind(token);
    }

    function progressHtml(info, phase, percent, message) {
      const steps = [
        ["verify", "校验安装包"],
        ["prepare", "准备安装"],
        ["restart", "重启完成"],
      ];
      const active = phase === "verifying" ? 0 : phase === "installing" ? 1 : 2;
      // A4：拿不到真实进度时用不确定态，不显示伪造百分比；完成(100)才写确定值。
      const clamped = clampPercent(percent);
      const indeterminate = clamped == null;
      const percentHtml = indeterminate
        ? ''
        : '<span class="update-percent" id="update-percent">' + clamped + '%</span>';
      const barAttrs = indeterminate
        ? ' aria-busy="true"'
        : ' aria-valuenow="' + clamped + '"';
      const barClass = "update-bar" + (indeterminate ? " indeterminate" : "");
      const fillStyle = indeterminate ? "" : ' style="width:' + clamped + '%"';
      return flowHtml(info) + '<div class="update-progress-card">' +
        '<div class="update-progress-head"><span class="spinner on" aria-hidden="true"></span><b>' +
        (phase === "verifying" ? "正在校验安装包" : phase === "installing" ? "正在准备安装" : "安装程序已启动") +
        '</b>' + percentHtml + '</div>' +
        '<div class="' + barClass + '" role="progressbar" aria-valuemin="0" aria-valuemax="100"' + barAttrs + '><i id="update-bar-fill"' + fillStyle + '></i></div>' +
        '<div class="update-steps">' + steps.map((s, i) => '<span class="' + (i < active ? "done" : i === active ? "active" : "") + '">' + (i < active ? "✓ " : "") + s[1] + '</span>').join("") + '</div>' +
        '<div class="update-progress-msg" id="update-progress-msg">' + escText(message) + '</div>' +
        '<div class="settings-status" id="update-sheet-status" role="status" aria-live="polite" aria-atomic="true"></div>' +
        (phase === "verifying" ? '<div class="sheet-actions"><span class="spacer"></span><button class="btn btn-ghost btn-sm" id="update-cancel">取消</button></div>' : '') +
        '</div>';
    }

    function setProgress(percent, message) {
      const st = getState();
      const doc = getDoc();
      const clamped = clampPercent(percent);
      const indeterminate = clamped == null;
      if (st) st.updatePercent = clamped;
      if (!doc) return;
      const p = doc.querySelector("#update-percent");
      if (p) {
        p.hidden = indeterminate;
        if (!indeterminate) p.textContent = clamped + "%";
      }
      const bar = doc.querySelector("#update-bar-fill");
      if (bar) bar.style.width = indeterminate ? "" : clamped + "%";
      const pr = doc.querySelector(".update-bar");
      if (pr) {
        pr.classList.toggle("indeterminate", indeterminate);
        if (indeterminate) {
          pr.setAttribute("aria-busy", "true");
          pr.removeAttribute("aria-valuenow");
        } else {
          pr.removeAttribute("aria-busy");
          pr.setAttribute("aria-valuenow", String(clamped));
        }
      }
      const msg = doc.querySelector("#update-progress-msg");
      if (msg && message) msg.textContent = message;
      const live = doc.querySelector("#update-sheet-status");
      if (live && message) live.textContent = message;
    }

    function cancelInstall(token) {
      const st = getState();
      if (!st || st.updatePhase !== "verifying") return;
      updateInstallSeq += 1;
      clearDoneTimer();
      st.updateInstalling = false;
      st.updatePhase = "idle";
      st.updatePercent = 0;
      st.updateMessage = "";
      renderSheet(st.updateInfo, token);
      syncUpdateBadgeFn();
      syncAboutUpdateFn();
    }

    function bind(token) {
      const doc = getDoc();
      if (!doc) return;
      doc.querySelector("#update-later")?.addEventListener("click", () => requestCloseSheetFn());
      doc.querySelector("#update-close")?.addEventListener("click", () => requestCloseSheetFn());
      doc.querySelector("#update-install")?.addEventListener("click", () => startInstall(token));
      doc.querySelector("#update-recheck")?.addEventListener("click", () => check(token));
      doc.querySelector("#update-open-dir")?.addEventListener("click", () => {
        invFn("open_folder", { kind: "updates" }).catch((e) => {
          const s = doc.querySelector("#update-sheet-status");
          if (s) { s.textContent = "打开更新目录失败：" + e; s.className = "settings-status err"; }
        });
      });
      doc.querySelector("#update-cancel")?.addEventListener("click", () => cancelInstall(token));
    }

    function renderSheet(info, token, checkError) {
      const doc = getDoc();
      const st = getState();
      const body = doc?.querySelector("#update-sheet-body");
      if (!body || !st || token !== getSheetToken()) return;
      const error = checkError || info?.error || "";
      const errorHtml = error ? '<div class="update-result err" role="alert">' + escText(error) + '</div>' : "";
      if (st.updateInstalling || st.updatePhase === "verifying" || st.updatePhase === "installing" || st.updatePhase === "done") {
        body.innerHTML = progressHtml(info, st.updatePhase, st.updatePercent, st.updateMessage || "正在处理更新…");
        if (st.updatePhase === "verifying") bind(token);
        return;
      }
      if (info?.available) return renderAvailable(body, info, token, errorHtml);
      return renderIdle(body, info, token, errorHtml);
    }

    async function check(token) {
      const doc = getDoc();
      const st = getState();
      const body = doc?.querySelector("#update-sheet-body");
      if (!body || !st || token !== getSheetToken()) return;
      updateInstallSeq += 1;
      clearDoneTimer();
      st.updateChecking = true;
      st.updateError = null;
      st.updatePhase = "checking";
      body.innerHTML = '<div class="update-progress-card"><div class="update-progress-head"><span class="spinner on" aria-hidden="true"></span><b>正在检查更新</b></div>' +
        '<div class="update-progress-msg">读取本机更新清单，校验签名与 SHA-256…</div></div>';
      syncUpdateBadgeFn();
      syncAboutUpdateFn();
      try {
        const info = await invFn("check_update");
        st.updateInfo = info;
        if (token === getSheetToken() && doc.querySelector("#update-sheet-body")) {
          st.updatePhase = "idle";
          renderSheet(info, token);
        }
      } catch (e) {
        st.updateError = String(e);
        if (token === getSheetToken() && doc.querySelector("#update-sheet-body")) {
          st.updatePhase = "idle";
          renderSheet(st.updateInfo, token, "检查更新失败：" + e);
        }
      } finally {
        st.updateChecking = false;
        syncUpdateBadgeFn();
        syncAboutUpdateFn();
      }
    }

    /** prepare 返回的 B 与用户确认的 A 不同：不安装，重新展示 B 并等用户再次确认。 */
    function reconfirm(prepared, token) {
      const st = getState();
      if (!st) return;
      updateInstallSeq += 1;
      clearDoneTimer();
      const shown = st.updateInfo && st.updateInfo.latest ? st.updateInfo.latest : "—";
      st.updateInstalling = false;
      st.updatePhase = "idle";
      st.updatePercent = 0;
      st.updateMessage = "";
      st.updatePrepared = null;
      st.updateError = null;
      st.updateInfo = Object.assign({}, st.updateInfo, {
        available: true,
        latest: prepared.version,
        notes: prepared.notes || "",
        file: prepared.file,
        size: prepared.size,
        sha256: prepared.sha256 || "",
        reconfirmed: true,
      });
      renderSheet(st.updateInfo, token, "更新清单已变化：此前展示 v" + shown + "，当前可安装 v" + prepared.version + "。已载入新版本说明，请确认后再点「安装并重启」。");
      syncUpdateBadgeFn();
      syncAboutUpdateFn();
    }

    async function startInstall(token) {
      const st = getState();
      const doc = getDoc();
      const info = st?.updateInfo;
      if (!st || !info?.available || st.updateInstalling || token !== getSheetToken()) return;
      let ok = false;
      try {
        ok = await confirmFn("将关闭软件并安装 v" + info.latest + "，完成后自动重启。继续？");
      } catch (e) {
        ok = false;
      }
      if (!ok || st.updateInstalling || token !== getSheetToken()) return;
      const seq = ++updateInstallSeq;
      clearDoneTimer();
      const alive = () =>
        seq === updateInstallSeq &&
        st.updateInstalling &&
        token === getSheetToken();
      const confirmed = updateIdentityOf(info);
      st.updateInstalling = true;
      st.updateError = null;
      st.updatePhase = "verifying";
      // A4：校验/安装阶段拿不到真实进度 → 不确定态，不伪造百分比。
      st.updatePercent = null;
      st.updateMessage = "正在读取本地安装包并校验签名…";
      renderSheet(info, token);
      syncUpdateBadgeFn();
      syncAboutUpdateFn();
      try {
        const prepared = await invFn("prepare_update");
        if (!alive()) return;
        // 窗口一（检查后、准备前）：prepare 拿到的是 B → 不得直接安装。
        if (updateIdentityDiffers(confirmed, prepared)) {
          reconfirm(prepared, token);
          return;
        }
        st.updatePrepared = prepared;
        setProgress(null, "签名有效，SHA-256 与清单一致");
        st.updateMessage = "签名有效，SHA-256 与清单一致";
        await new Promise((r) => setTimeoutFn(r, 450));
        if (!alive()) return;
        // 窗口二（准备后、执行前）：再 prepare 一次；清单若又变了也不能按旧确认安装。
        const recheck = await invFn("prepare_update");
        if (!alive()) return;
        if (updateIdentityDiffers(updateIdentityOf(prepared), recheck)) {
          reconfirm(recheck, token);
          return;
        }
        st.updatePrepared = recheck;
        st.updatePhase = "installing";
        st.updateMessage = "正在启动安装助手，软件即将关闭并自动重启…";
        renderSheet(info, token);
        syncUpdateBadgeFn();
        syncAboutUpdateFn();
        setProgress(null, st.updateMessage);
        const msg = await invFn("install_update");
        if (!alive()) return;
        st.updatePhase = "done";
        st.updateInstalling = false;
        st.updatePercent = 100;
        st.updateMessage = msg || "安装程序已启动，软件即将重启。";
        renderSheet(info, token);
        syncUpdateBadgeFn();
        syncAboutUpdateFn();
        doneTimer = setTimeoutFn(() => {
          doneTimer = null;
          if (seq !== updateInstallSeq || token !== getSheetToken() || st.updatePhase !== "done") return;
          st.updateInstalling = false;
          const s = doc?.querySelector("#update-sheet-status");
          if (s) {
            s.textContent = "安装助手已启动；若软件没有自动关闭，请手动退出后重新打开。";
            s.className = "settings-status err";
          }
          syncUpdateBadgeFn();
          syncAboutUpdateFn();
        }, 15000);
      } catch (e) {
        if (seq !== updateInstallSeq || token !== getSheetToken()) return;
        st.updateInstalling = false;
        st.updatePhase = "failed";
        st.updateError = String(e);
        renderSheet(st.updateInfo, token, "更新失败：" + e);
        syncUpdateBadgeFn();
        syncAboutUpdateFn();
      }
    }

    function showToast(text) {
      const doc = getDoc();
      if (!doc || !doc.body || typeof doc.createElement !== "function") return;
      const el = doc.createElement("div");
      el.className = "app-toast update-toast";
      el.setAttribute("role", "status");
      el.innerHTML = '<span class="update-toast-icon">✓</span><span>' + escText(text) + '</span>';
      doc.body.appendChild(el);
      rafFn(() => el.classList.add("show"));
      setTimeoutFn(() => { el.classList.remove("show"); setTimeoutFn(() => el.remove(), 300); }, 6000);
    }

    function afterCheck(info) {
      if (!info) return;
      const last = info.last_result;
      const storage = getStorage();
      if (last && last.status === "success" && last.version === info.current) {
        const key = "shisui-updated-" + info.current;
        if (storage && !storage.getItem(key)) {
          storage.setItem(key, "1");
          showToast("已更新到 v" + info.current);
        }
      }
    }

    return {
      progressHtml,
      renderSheet,
      check,
      startInstall,
      cancelInstall,
      afterCheck,
    };
  }

  const defaultController = createUpdateController();

  API.escText = escText;
  API.clampPercent = clampPercent;
  API.progressHtml = defaultController.progressHtml;
  API.renderSheet = defaultController.renderSheet;
  API.check = defaultController.check;
  API.startInstall = defaultController.startInstall;
  API.afterCheck = defaultController.afterCheck;
  API.updateIdentityOf = updateIdentityOf;
  API.updateIdentityDiffers = updateIdentityDiffers;
  API.createUpdateController = createUpdateController;

  if (typeof window !== "undefined") {
    window.ShisuiUpdateUI = API;
    // 保留原有入口与事件绑定；app.js 中旧的重复实现已移除。
    window.renderUpdateSheet = (info, token, err) => defaultController.renderSheet(info, token, err);
    window.runUpdateSheetCheck = (token) => defaultController.check(token);
    window.startUpdateInstall = (token) => defaultController.startInstall(token);
    window.bindUpdateSheetActions = () => {};
  }
  if (typeof module === "object" && module.exports) {
    module.exports = API;
  }
})();
