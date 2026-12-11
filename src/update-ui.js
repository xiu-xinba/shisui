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
  // app.js 的 renderUpdateSheet 在加载后被本文件的 renderSheet 覆盖；该函数是实际生效的
  // 更新弹层，所以四步流程条也要在这里输出（与 app.js 同文案，只做视觉指引）。
  const flowHtml = (info) => {
    const phase = typeof state !== "undefined" && state ? state.updatePhase : "";
    // done 不是 brief 里的分支：安装完成后四步全部标为完成。
    const step = phase === "installing" ? 4 : phase === "verifying" ? 3 : phase === "done" ? 5 : info?.available ? 2 : 1;
    return '<ol class="update-flow" aria-label="更新步骤">' + ["检查", "确认版本", "校验", "安装"].map((label, i) => {
      const st = i + 1 < step ? "done" : i + 1 === step ? "current" : "next";
      return '<li data-state="' + st + '">' + (i + 1) + " " + label + "</li>";
    }).join("") + "</ol>";
  };

  // 展示中的 A 与 prepare 实际可装的 B 是否同一份更新：版本/文件/大小（有 SHA 时也比）。
  // check_update 的展示信息没有 sha256，prepare 才有；因此 SHA 只在一侧存在时不参与比较。
  function updateIdentityOf(source) {
    const s = source || {};
    const version = String(s.version ?? s.latest ?? "").trim();
    const file = String(s.file ?? "").trim();
    const size = Number.isFinite(Number(s.size)) && Number(s.size) > 0 ? Number(s.size) : null;
    const sha = String(s.sha256 ?? s.sha ?? "").trim().toLowerCase();
    return { version, file, size, sha };
  }

  function updateIdentityDiffers(shown, prepared) {
    const a = updateIdentityOf(shown);
    const b = updateIdentityOf(prepared);
    if (!b.version) return true;
    if (a.version !== b.version) return true;
    if (a.file && b.file && a.file !== b.file) return true;
    if (a.size && b.size && a.size !== b.size) return true;
    if (a.sha && b.sha && a.sha !== b.sha) return true;
    return false;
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
      '<div class="settings-status" id="update-sheet-status" role="status" aria-live="polite">' + escText(message) + '</div>' +
      (phase === "verifying" ? '<div class="sheet-actions"><span class="spacer"></span><button class="btn btn-ghost btn-sm" id="update-cancel">取消</button></div>' : '') +
      '</div>';
  }

  function setProgress(percent, message) {
    const clamped = clampPercent(percent);
    const indeterminate = clamped == null;
    state.updatePercent = clamped;
    const p = document.querySelector("#update-percent");
    if (p) {
      p.hidden = indeterminate;
      if (!indeterminate) p.textContent = state.updatePercent + "%";
    }
    const bar = document.querySelector("#update-bar-fill");
    if (bar) bar.style.width = indeterminate ? "" : state.updatePercent + "%";
    const pr = document.querySelector(".update-bar");
    if (pr) {
      pr.classList.toggle("indeterminate", indeterminate);
      if (indeterminate) {
        pr.setAttribute("aria-busy", "true");
        pr.removeAttribute("aria-valuenow");
      } else {
        pr.removeAttribute("aria-busy");
        pr.setAttribute("aria-valuenow", String(state.updatePercent));
      }
    }
    const msg = document.querySelector("#update-progress-msg");
    if (msg && message) msg.textContent = message;
  }

  function bind(token) {
    document.querySelector("#update-later")?.addEventListener("click", () => requestCloseSheet());
    document.querySelector("#update-close")?.addEventListener("click", () => requestCloseSheet());
    document.querySelector("#update-install")?.addEventListener("click", () => startInstall(token));
    document.querySelector("#update-recheck")?.addEventListener("click", () => check(token));
    document.querySelector("#update-open-dir")?.addEventListener("click", () => {
      inv("open_folder", { kind: "updates" }).catch((e) => {
        const s = document.querySelector("#update-sheet-status");
        if (s) { s.textContent = "打开更新目录失败：" + e; s.className = "settings-status err"; }
      });
    });
    document.querySelector("#update-cancel")?.addEventListener("click", () => {
      if (state.updatePhase !== "verifying") return;
      state.updateInstalling = false;
      state.updatePhase = "idle";
      renderSheet(state.updateInfo, token);
      syncUpdateBadge();
      syncAboutUpdate();
    });
  }

  function renderSheet(info, token, checkError) {
    const body = document.querySelector("#update-sheet-body");
    if (!body || token !== updateSheetRun) return;
    const error = checkError || info?.error || "";
    const errorHtml = error ? '<div class="update-result err" role="alert">' + escText(error) + '</div>' : "";
    if (state.updateInstalling || state.updatePhase === "verifying" || state.updatePhase === "installing" || state.updatePhase === "done") {
      body.innerHTML = progressHtml(info, state.updatePhase, state.updatePercent, state.updateMessage || "正在处理更新…");
      if (state.updatePhase === "verifying") bind(token);
      return;
    }
    if (info?.available) return renderAvailable(body, info, token, errorHtml);
    return renderIdle(body, info, token, errorHtml);
  }

  async function check(token) {
    const body = document.querySelector("#update-sheet-body");
    if (!body || token !== updateSheetRun) return;
    state.updateChecking = true;
    state.updateError = null;
    state.updatePhase = "checking";
    body.innerHTML = '<div class="update-progress-card"><div class="update-progress-head"><span class="spinner on" aria-hidden="true"></span><b>正在检查更新</b></div>' +
      '<div class="update-progress-msg">读取本机更新清单，校验签名与 SHA-256…</div></div>';
    syncUpdateBadge();
    syncAboutUpdate();
    try {
      const info = await inv("check_update");
      state.updateInfo = info;
      if (token === updateSheetRun && document.querySelector("#update-sheet-body")) renderSheet(info, token);
    } catch (e) {
      state.updateError = String(e);
      if (token === updateSheetRun && document.querySelector("#update-sheet-body")) renderSheet(state.updateInfo, token, "检查更新失败：" + e);
    } finally {
      state.updateChecking = false;
      syncUpdateBadge();
      syncAboutUpdate();
    }
  }

  /** prepare 返回的 B 与用户确认的 A 不同：不安装，重新展示 B 并等用户再次确认。 */
  function reconfirm(prepared, token) {
    const shown = state.updateInfo && state.updateInfo.latest ? state.updateInfo.latest : "—";
    state.updateInstalling = false;
    state.updatePhase = "idle";
    state.updatePercent = 0;
    state.updateMessage = "";
    state.updatePrepared = null;
    state.updateError = null;
    state.updateInfo = Object.assign({}, state.updateInfo, {
      available: true,
      latest: prepared.version,
      notes: prepared.notes || "",
      file: prepared.file,
      size: prepared.size,
    });
    renderSheet(state.updateInfo, token, "更新清单已变化：此前展示 v" + shown + "，当前可安装 v" + prepared.version + "。已载入新版本说明，请确认后再点「安装并重启」。");
    syncUpdateBadge();
    syncAboutUpdate();
  }

  async function startInstall(token) {
    const info = state.updateInfo;
    if (!info?.available || state.updateInstalling || token !== updateSheetRun) return;
    let ok = false;
    try {
      ok = await confirm("将关闭软件并安装 v" + info.latest + "，完成后自动重启。继续？");
    } catch (e) {
      ok = false;
    }
    if (!ok || token !== updateSheetRun) return;
    const alive = () => state.updateInstalling && token === updateSheetRun;
    const confirmed = updateIdentityOf(info);
    state.updateInstalling = true;
    state.updateError = null;
    state.updatePhase = "verifying";
    // A4：校验/安装阶段拿不到真实进度 → 不确定态，不伪造百分比。
    state.updatePercent = null;
    state.updateMessage = "正在读取本地安装包并校验签名…";
    renderSheet(info, token);
    syncUpdateBadge();
    syncAboutUpdate();
    try {
      const prepared = await inv("prepare_update");
      if (!alive()) return;
      // 窗口一（检查后、准备前）：prepare 拿到的是 B → 不得直接安装。
      if (updateIdentityDiffers(confirmed, prepared)) {
        reconfirm(prepared, token);
        return;
      }
      state.updatePrepared = prepared;
      setProgress(null, "签名有效，SHA-256 与清单一致");
      state.updateMessage = "签名有效，SHA-256 与清单一致";
      await new Promise((r) => setTimeout(r, 450));
      if (!alive()) return;
      // 窗口二（准备后、执行前）：再 prepare 一次；清单若又变了也不能按旧确认安装。
      const recheck = await inv("prepare_update");
      if (!alive()) return;
      if (updateIdentityDiffers(updateIdentityOf(prepared), recheck)) {
        reconfirm(recheck, token);
        return;
      }
      state.updatePrepared = recheck;
      state.updatePhase = "installing";
      state.updateMessage = "正在启动安装助手，软件即将关闭并自动重启…";
      renderSheet(info, token);
      syncUpdateBadge();
      setProgress(null, state.updateMessage);
      const msg = await inv("install_update");
      if (token !== updateSheetRun) return;
      state.updatePhase = "done";
      state.updatePercent = 100;
      state.updateMessage = msg || "安装程序已启动，软件即将重启。";
      renderSheet(info, token);
      syncUpdateBadge();
      syncAboutUpdate();
      setTimeout(() => {
        if (!state.updateInstalling) return;
        state.updateInstalling = false;
        const s = document.querySelector("#update-sheet-status");
        if (s) { s.textContent = "安装助手已启动；若软件没有自动关闭，请手动退出后重新打开。"; s.className = "settings-status err"; }
        syncUpdateBadge();
        syncAboutUpdate();
      }, 15000);
    } catch (e) {
      state.updateInstalling = false;
      state.updatePhase = "failed";
      state.updateError = String(e);
      renderSheet(state.updateInfo, token, "更新失败：" + e);
      syncUpdateBadge();
      syncAboutUpdate();
    }
  }

  function afterCheck(info) {
    if (!info) return;
    const last = info.last_result;
    if (last && last.status === "success" && last.version === info.current) {
      const key = "shisui-updated-" + info.current;
      if (!sessionStorage.getItem(key)) {
        sessionStorage.setItem(key, "1");
        showToast("已更新到 v" + info.current);
      }
    }
  }

  function showToast(text) {
    const el = document.createElement("div");
    el.className = "app-toast update-toast";
    el.setAttribute("role", "status");
    el.innerHTML = '<span class="update-toast-icon">✓</span><span>' + escText(text) + '</span>';
    document.body.appendChild(el);
    requestAnimationFrame(() => el.classList.add("show"));
    setTimeout(() => { el.classList.remove("show"); setTimeout(() => el.remove(), 300); }, 6000);
  }

  API.escText = escText;
  API.clampPercent = clampPercent;
  API.progressHtml = progressHtml;
  API.renderSheet = renderSheet;
  API.check = check;
  API.startInstall = startInstall;
  API.afterCheck = afterCheck;
  API.updateIdentityOf = updateIdentityOf;
  API.updateIdentityDiffers = updateIdentityDiffers;
  window.ShisuiUpdateUI = API;
  // 覆盖 app.js 中的旧更新实现，保留原有入口与事件绑定。
  window.renderUpdateSheet = (info, token, err) => renderSheet(info, token, err);
  window.runUpdateSheetCheck = (token) => check(token);
  window.startUpdateInstall = (token) => startInstall(token);
  window.bindUpdateSheetActions = () => {};
})();