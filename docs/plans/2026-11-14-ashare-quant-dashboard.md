# 《A股持仓参谋》实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 本地 Streamlit 仪表盘：ETF 持仓的规则信号（加仓/持有/减仓）+ 市场温度计 + 估值刻度 + 风险提示 + AI 解读。

**Architecture:** 纯函数信号引擎（pandas Series 进、EtfSignal 出）+ 带当日 SQLite 缓存的 akshare 数据层 + OpenAI 兼容 AI 解读（无 key 降级）+ Streamlit 三页签 UI。信号引擎与数据/网络完全隔离，便于测试。

**Tech Stack:** Python 3.12、Streamlit、AkShare、pandas、Plotly、openai、pytest。

**Spec:** `docs/specs/2026-11-14-ashare-quant-dashboard-design.md`

## Global Constraints

- Python 3.12，虚拟环境位于项目 `.venv/`，所有命令用 `.venv/Scripts/python.exe`
- 界面文案全部中文；每个页面固定显示免责声明："分析仅供参考，不构成投资建议"
- 测试不访问网络：数据层通过注入 fetch 函数测试
- akshare 接口名可能随版本变化：数据层实现后必须跑通 Task 2 的冒烟脚本才算完成
- 项目目录：`D:\Desktop\code\just a demo\ashare-quant\`，git 仓库根即此目录
- RSI、MA、波动率自行实现（pandas），不引入 TA-Lib

---

### Task 1: 环境与项目骨架

**Files:**
- Create: `requirements.txt`, `.gitignore`, `quant/__init__.py`, `tests/__init__.py`

**Interfaces:**
- Produces: 可用的 `.venv/Scripts/python.exe`，git 仓库，包骨架

- [ ] **Step 1: 安装 Python 3.12**

```bash
winget install --id Python.Python.3.12 --disable-interactivity --accept-package-agreements --accept-source-agreements
PY="$LOCALAPPDATA/Programs/Python/Python312/python.exe"
"$PY" --version   # 期望: Python 3.12.x
```
若 `--scope user` 或路径不同，用 `winget list Python.Python.3.12` 定位实际安装路径。

- [ ] **Step 2: 建目录、venv、git**

```bash
cd "/d/Desktop/code/just a demo/ashare-quant"
"$PY" -m venv .venv
git init -b main
mkdir -p quant tests docs/plans
touch quant/__init__.py tests/__init__.py
```

- [ ] **Step 3: 写 `requirements.txt` 与 `.gitignore`**

```text
streamlit>=1.39
akshare>=1.15
pandas>=2.2
plotly>=5.24
openai>=1.50
pytest>=8.0
```

```gitignore
.venv/
__pycache__/
*.pyc
cache.db
holdings.json
ai_config.json
.godot/
```

- [ ] **Step 4: 装依赖并验证**

```bash
.venv/Scripts/python.exe -m pip install -r requirements.txt
.venv/Scripts/python.exe -c "import streamlit, akshare, pandas, plotly, openai, pytest; print('deps ok')"
```
Expected: 输出 `deps ok`

- [ ] **Step 5: Commit**

```bash
git add -A && git commit -m "chore: 项目骨架与依赖"
```

---

### Task 2: 信号引擎 `quant/signals.py`（纯函数，TDD）

**Files:**
- Create: `quant/signals.py`
- Test: `tests/test_signals.py`

**Interfaces:**
- Produces:
  - `sma(close: pd.Series, n: int) -> pd.Series`
  - `rsi_wilder(close: pd.Series, n: int = 14) -> pd.Series`
  - `drawdown_depth(close: pd.Series, window: int = 60) -> float`（0=创新高，正数=回撤深度）
  - `annual_vol(close: pd.Series, window: int = 20) -> float`（年化，242 交易日）
  - `etf_signal(close: pd.Series, code: str, name: str = "") -> EtfSignal`
  - `@dataclass EtfSignal: code:str; name:str; verdict:str("加仓"|"持有"|"减仓"); score:int; reasons:list[str]; metrics:dict`
  - `market_temperature(adv_ratio: float, amount_pct: float, above_ma60: bool) -> float`
  - `temp_band(t: float) -> str`（<30 冷却 / >70 过热 / 其余 中性）
  - `percentile_last(series: pd.Series) -> float`（最后一个值的历史分位 0~1）

- [ ] **Step 1: 写失败测试 `tests/test_signals.py`**

```python
import numpy as np
import pandas as pd
import pytest
from quant.signals import (etf_signal, market_temperature, percentile_last,
                           rsi_wilder, temp_band, drawdown_depth, annual_vol)


def _uptrend(n=80, start=1.0, step=0.01):
    return pd.Series(start * (1 + step) ** np.arange(n))


def _downtrend(n=80, start=2.0, step=0.01):
    return pd.Series(start * (1 - step) ** np.arange(n))


def _sine(n=80, amp=0.06, freq=0.25):
    """围绕 1.0 振荡 ±6% 的横盘序列，末段既非新高也非新低。"""
    return pd.Series(1.0 + amp * np.sin(np.arange(n) * freq))


def test_uptrend_scores_bullish():
    s = etf_signal(_uptrend(), "510300", "测试ETF")
    assert s.verdict == "加仓"
    assert s.score >= 2
    assert len(s.reasons) >= 3


def test_downtrend_scores_bearish():
    s = etf_signal(_downtrend(), "510300", "测试ETF")
    assert s.verdict == "减仓"
    assert s.score <= -2


def test_oscillating_holds():
    s = etf_signal(_sine(), "510300", "测试ETF")
    assert s.verdict == "持有"
    assert -2 < s.score < 2


def test_insufficient_data_raises():
    with pytest.raises(ValueError):
        etf_signal(_uptrend(n=50), "510300")


def test_rsi_extremes():
    up = _uptrend(40, step=0.02)
    down = _downtrend(40, step=0.02)
    assert rsi_wilder(up).iloc[-1] > 95
    assert rsi_wilder(down).iloc[-1] < 5


def test_metrics_filled():
    s = etf_signal(_uptrend(), "510300")
    for key in ("ma20", "ma60", "ret20", "rsi14", "dd60", "ann_vol"):
        assert key in s.metrics


def test_temperature_bands():
    hot = market_temperature(0.8, 0.9, True)
    cold = market_temperature(0.2, 0.1, False)
    assert hot > 70 and temp_band(hot) == "过热"
    assert cold < 30 and temp_band(cold) == "冷却"
    mid = market_temperature(0.5, 0.5, True)
    assert temp_band(mid) == "中性"


def test_percentile_last():
    s = pd.Series([1, 2, 3, 4, 5], dtype=float)
    assert percentile_last(s) == 1.0
    s2 = pd.Series([5, 4, 3, 2, 1], dtype=float)
    assert percentile_last(s2) == 0.2


def test_drawdown_and_vol():
    up = _uptrend(80)
    assert drawdown_depth(up) == pytest.approx(0.0, abs=1e-6)
    assert annual_vol(up) >= 0
```

- [ ] **Step 2: 跑测试确认失败**

```bash
.venv/Scripts/python.exe -m pytest tests/test_signals.py -q
```
Expected: FAIL（ModuleNotFoundError: quant.signals 或 ImportError）

- [ ] **Step 3: 实现 `quant/signals.py`**

```python
"""规则信号引擎：纯函数，不触网、不读盘，便于测试。"""
from dataclasses import dataclass, field

import numpy as np
import pandas as pd

TRADING_DAYS = 242  # A股年均交易日


@dataclass
class EtfSignal:
    code: str
    name: str
    verdict: str          # 加仓 / 持有 / 减仓
    score: int
    reasons: list = field(default_factory=list)
    metrics: dict = field(default_factory=dict)


def sma(close: pd.Series, n: int) -> pd.Series:
    return close.rolling(n).mean()


def rsi_wilder(close: pd.Series, n: int = 14) -> pd.Series:
    delta = close.diff()
    gain = delta.clip(lower=0.0)
    loss = -delta.clip(upper=0.0)
    avg_gain = gain.ewm(alpha=1 / n, min_periods=n, adjust=False).mean()
    avg_loss = loss.ewm(alpha=1 / n, min_periods=n, adjust=False).mean()
    rs = avg_gain / avg_loss.replace(0.0, np.nan)
    out = 100 - 100 / (1 + rs)                       # rs=nan → nan
    out = out.where(avg_gain != 0, 0.0)              # 纯下跌 → 0
    out = out.where(avg_loss != 0, 100.0)            # 纯上涨 → 100
    return out.mask((avg_gain == 0) & (avg_loss == 0), 50.0)  # 完全无波动 → 中性


def drawdown_depth(close: pd.Series, window: int = 60) -> float:
    tail = close.tail(window)
    return max(0.0, float(1 - close.iloc[-1] / tail.max()))


def annual_vol(close: pd.Series, window: int = 20) -> float:
    ret = close.tail(window + 1).pct_change().dropna()
    return float(ret.std(ddof=1) * np.sqrt(TRADING_DAYS)) if len(ret) >= 2 else 0.0


def percentile_last(series: pd.Series) -> float:
    s = series.dropna()
    if len(s) == 0:
        return float("nan")
    return float((s <= s.iloc[-1]).mean())


def etf_signal(close: pd.Series, code: str, name: str = "") -> EtfSignal:
    if len(close) < 70:
        raise ValueError(f"需要至少 70 个交易日数据，当前 {len(close)}")
    close = close.astype(float)
    ma20, ma60 = sma(close, 20).iloc[-1], sma(close, 60).iloc[-1]
    px = float(close.iloc[-1])
    r14 = float(rsi_wilder(close).iloc[-1])
    ret20 = px / float(close.iloc[-21]) - 1
    dd60 = drawdown_depth(close)

    score, reasons = 0, []
    if px > ma20:
        score += 1; reasons.append(f"收盘 {px:.3f} 在 MA20({ma20:.3f}) 上方，短线趋势向上")
    else:
        score -= 1; reasons.append(f"收盘 {px:.3f} 跌破 MA20({ma20:.3f})，短线趋势转弱")
    if ma20 > ma60:
        score += 1; reasons.append("MA20 > MA60，中期多头排列")
    else:
        score -= 1; reasons.append("MA20 < MA60，中期空头排列")
    if ret20 > 0:
        score += 1; reasons.append(f"20 日涨幅 {ret20:+.1%}，动量为正")
    elif ret20 < -0.05:
        score -= 1; reasons.append(f"20 日跌幅 {ret20:+.1%}，动量偏弱")
    if r14 > 70:
        score -= 1; reasons.append(f"RSI(14)={r14:.0f} 超买，追高需谨慎")
    elif r14 < 30:
        score += 1; reasons.append(f"RSI(14)={r14:.0f} 偏超卖，关注反弹")
    if dd60 < 0.01:
        score += 1; reasons.append(f"距 60 日高点仅 {dd60:.1%}，接近创新高，走势强势")
    elif dd60 > 0.15:
        score -= 1; reasons.append(f"距 60 日高点回撤 {dd60:.1%}，趋势偏弱")

    verdict = "加仓" if score >= 2 else ("减仓" if score <= -2 else "持有")
    metrics = {"ma20": round(ma20, 4), "ma60": round(ma60, 4),
               "ret20": round(ret20, 4), "rsi14": round(r14, 1),
               "dd60": round(dd60, 4), "ann_vol": round(annual_vol(close), 4)}
    return EtfSignal(code=code, name=name or code, verdict=verdict,
                     score=score, reasons=reasons, metrics=metrics)


def market_temperature(adv_ratio: float, amount_pct: float, above_ma60: bool) -> float:
    """adv_ratio=上涨家数占比, amount_pct=成交额历史分位, 均为 0~1。"""
    t = (0.4 * adv_ratio * 100 + 0.3 * amount_pct * 100
         + 0.3 * (65 if above_ma60 else 35))
    return round(t, 1)


def temp_band(t: float) -> str:
    return "过热" if t > 70 else ("冷却" if t < 30 else "中性")
```

注意 `rsi_wilder` 的边界处理：持续单边上涨（avg_loss=0）→ 100，持续单边下跌（avg_gain=0）→ 0，完全无波动 → 50，全部有定义不产生 NaN。

- [ ] **Step 4: 跑测试确认通过**

```bash
.venv/Scripts/python.exe -m pytest tests/test_signals.py -q
```
Expected: 全部 PASS（`_sine` 末段得分为 ±1~0，必然落在"持有"档；若失败先检查实现是否与计划一致）

- [ ] **Step 5: Commit**

```bash
git add quant/signals.py tests/test_signals.py
git commit -m "feat: 信号引擎（趋势/动量/回撤/温度计）"
```

---

### Task 3: 风险规则 `quant/risk.py`（TDD）

**Files:**
- Create: `quant/risk.py`
- Test: `tests/test_risk.py`

**Interfaces:**
- Consumes: `quant.signals.sma`
- Produces:
  - `@dataclass RiskItem: level:str("警示"|"关注"); text:str`
  - `index_risks(close: pd.Series) -> list[RiskItem]`
  - `position_ref(avg_score: int, temperature: float) -> str`

- [ ] **Step 1: 写失败测试 `tests/test_risk.py`**

```python
import numpy as np
import pandas as pd
from quant.risk import index_risks, position_ref


def _series_with_crash():
    base = np.full(30, 100.0)
    base[-1] = 96.0          # 最后一日 -4%
    return pd.Series(base)


def test_crash_banner():
    items = index_risks(_series_with_crash())
    assert any("急跌" in i.text for i in items)


def test_no_risk_in_calm_uptrend():
    n = 80
    close = pd.Series(100 * (1 + 0.003) ** np.arange(n))
    assert index_risks(close) == []


def test_streak_banner():
    down = np.linspace(110, 100, 40)  # 长期缓跌
    close = pd.Series(down)
    items = index_risks(close)
    assert isinstance(items, list)   # 至少不崩；可能触发连续下跌/趋势弱提示


def test_position_ref_words():
    assert "上调" in position_ref(3, 50)
    assert "下调" in position_ref(-3, 50)
    assert "维持" in position_ref(0, 50)
    assert "过热" in position_ref(3, 80)
    assert "冷却" in position_ref(-1, 20)
```

- [ ] **Step 2: 跑测试确认失败**

```bash
.venv/Scripts/python.exe -m pytest tests/test_risk.py -q
```
Expected: FAIL（ModuleNotFoundError）

- [ ] **Step 3: 实现 `quant/risk.py`**

```python
"""市场层风险规则与仓位参考文案。"""
from dataclasses import dataclass

import pandas as pd

from quant.signals import sma, annual_vol


@dataclass
class RiskItem:
    level: str   # 警示 / 关注
    text: str


def index_risks(close: pd.Series) -> list:
    if len(close) < 70:
        return []
    items = []
    day_ret = float(close.iloc[-1] / close.iloc[-2] - 1)
    if day_ret <= -0.03:
        items.append(RiskItem("警示", f"指数单日大跌 {day_ret:+.1%}，出现急跌行情，注意控制仓位"))
    ma20 = float(sma(close, 20).iloc[-1])
    below = float(close.iloc[-1]) < ma20
    diff = close.diff().iloc[-5:]
    if below and bool((diff < 0).all()):
        items.append(RiskItem("警示", "指数处于 MA20 下方且连续 5 日下跌，短线情绪偏弱"))
    vol = annual_vol(close)
    if vol > 0.30:
        items.append(RiskItem("关注", f"近 20 日年化波动率 {vol:.0%}，波动显著放大"))
    return items


def position_ref(avg_score: int, temperature: float) -> str:
    if avg_score >= 2:
        base = "信号整体偏多，可考虑小幅上调风险仓位（如 +5%~15%）"
    elif avg_score <= -2:
        base = "信号整体偏空，可考虑小幅下调风险仓位（如 -5%~15%）"
    else:
        base = "信号整体中性，建议维持现有仓位结构"
    if temperature > 70:
        return base + "；当前市场偏过热，避免追高，分批操作"
    if temperature < 30:
        return base + "；当前市场偏冷却，分批布局、留足现金"
    return base
```

- [ ] **Step 4: 跑测试确认通过**

```bash
.venv/Scripts/python.exe -m pytest tests/test_risk.py -q
```
Expected: PASS

- [ ] **Step 5: Commit**

```bash
git add quant/risk.py tests/test_risk.py
git commit -m "feat: 风险规则与仓位参考"
```

---

### Task 4: 数据层 `quant/data.py`（缓存逻辑 TDD + 接口冒烟）

**Files:**
- Create: `quant/data.py`
- Test: `tests/test_data_cache.py`

**Interfaces:**
- Consumes: 无（自包含）
- Produces:
  - `cached(key: str, fetch: Callable[[], pd.DataFrame], db_path: str = "cache.db") -> pd.DataFrame`（当日命中不重复请求；请求失败回退旧缓存并带 `df.attrs["stale"]=True`）
  - `etf_daily(code: str) -> pd.DataFrame`（列 date/open/high/low/close/volume/amount，约 250 日）
  - `etf_name_map() -> dict[str, str]`
  - `index_daily(symbol: str = "000300") -> pd.DataFrame`（同上列结构）
  - `market_breadth() -> dict`（adv, dec, flat, adv_ratio, amount, amount_pct）
  - `index_pe_percentile(name: str = "沪深300") -> dict`（name, pe, pct）
  - `set_db_path(path)` 供测试切换库文件

- [ ] **Step 1: 写失败测试 `tests/test_data_cache.py`**

```python
import pandas as pd
import pytest
from quant import data


@pytest.fixture
def tmp_db(tmp_path):
    data.set_db_path(str(tmp_path / "cache.db"))
    yield
    data.set_db_path("cache.db")


def _df(v=1.0):
    return pd.DataFrame({"close": [v]})


def test_same_day_cache_hits_once(tmp_db):
    calls = []
    def fetch():
        calls.append(1)
        return _df()
    data.cached("k", fetch)
    data.cached("k", fetch)
    assert len(calls) == 1


def test_fetch_failure_falls_back_to_stale(tmp_db):
    def good():
        return _df(2.0)
    def bad():
        raise RuntimeError("network down")
    data.cached("k", good)
    df = data.cached("k", bad)
    assert df["close"].iloc[0] == 2.0
    assert df.attrs.get("stale") is True


def test_fetch_failure_no_cache_raises(tmp_db):
    def bad():
        raise RuntimeError("network down")
    with pytest.raises(RuntimeError):
        data.cached("never", bad)
```

- [ ] **Step 2: 跑测试确认失败**

```bash
.venv/Scripts/python.exe -m pytest tests/test_data_cache.py -q
```
Expected: FAIL

- [ ] **Step 3: 实现 `quant/data.py`**

```python
"""数据层：akshare 拉取 + 当日 SQLite 缓存 + 失效回退。"""
import datetime as dt
import pickle
import sqlite3
from typing import Callable

import akshare as ak
import pandas as pd

_DB_PATH = "cache.db"


def set_db_path(path: str) -> None:
    global _DB_PATH
    _DB_PATH = path


def _conn() -> sqlite3.Connection:
    con = sqlite3.connect(_DB_PATH)
    con.execute("CREATE TABLE IF NOT EXISTS cache"
                "(key TEXT PRIMARY KEY, day TEXT, fetched_at TEXT, payload BLOB)")
    return con


def _mark_stale(obj):
    """DataFrame 用 attrs，dict 用键名，统一打"数据过期"标记。"""
    if isinstance(obj, pd.DataFrame):
        obj.attrs["stale"] = True
    elif isinstance(obj, dict):
        obj["stale"] = True
    return obj


def cached(key: str, fetch: Callable[[], pd.DataFrame]):
    today = dt.date.today().isoformat()
    with _conn() as con:
        row = con.execute("SELECT day, payload FROM cache WHERE key=?",
                          (key,)).fetchone()
    if row and row[0] == today:
        obj = pickle.loads(row[1])
        if isinstance(obj, pd.DataFrame):
            obj.attrs.pop("stale", None)
        elif isinstance(obj, dict):
            obj.pop("stale", None)
        return obj
    try:
        obj = fetch()
    except Exception:
        if row:  # 旧缓存兜底
            return _mark_stale(pickle.loads(row[1]))
        raise
    with _conn() as con:
        con.execute("INSERT OR REPLACE INTO cache VALUES(?,?,?,?)",
                    (key, today, dt.datetime.now().isoformat(" "),
                     pickle.dumps(obj)))
    return obj


_COLS = {"日期": "date", "开盘": "open", "收盘": "close", "最高": "high",
         "最低": "low", "成交量": "volume", "成交额": "amount"}


def _norm(df: pd.DataFrame) -> pd.DataFrame:
    df = df.rename(columns=_COLS)
    df["date"] = pd.to_datetime(df["date"])
    keep = [c for c in ("date", "open", "high", "low", "close", "volume", "amount")
            if c in df.columns]
    return df[keep].sort_values("date").reset_index(drop=True)


def _daterange(days: int):
    end = dt.date.today()
    start = end - dt.timedelta(days=days)
    return start.strftime("%Y%m%d"), end.strftime("%Y%m%d")


def etf_daily(code: str) -> pd.DataFrame:
    start, end = _daterange(400)
    def fetch():
        return _norm(ak.fund_etf_hist_em(symbol=code, period="daily",
                                         start_date=start, end_date=end,
                                         adjust="qfq"))
    return cached(f"etf:{code}", fetch)


def index_daily(symbol: str = "000300") -> pd.DataFrame:
    start, end = _daterange(400)
    def fetch():
        return _norm(ak.index_zh_a_hist(symbol=symbol, period="daily",
                                        start_date=start, end_date=end))
    return cached(f"idx:{symbol}", fetch)


def etf_name_map() -> dict:
    def fetch():
        spot = ak.fund_etf_spot_em()
        return spot.set_index("代码")["名称"].to_dict()
    return cached("etf_names", fetch)


def market_breadth() -> dict:
    def fetch():
        spot = ak.stock_zh_a_spot_em()
        chg = pd.to_numeric(spot["涨跌幅"], errors="coerce").dropna()
        adv = int((chg > 0).sum()); dec = int((chg < 0).sum())
        flat = int(len(chg) - adv - dec)
        amount = float(pd.to_numeric(spot["成交额"], errors="coerce").fillna(0).sum())
        return pd.DataFrame([{"adv": adv, "dec": dec, "flat": flat, "amount": amount}])
    row = cached("breadth", fetch).iloc[0].to_dict()
    total = row["adv"] + row["dec"] or 1
    idx = index_daily("000001")           # 上证指数成交额序列做分位
    amount_pct = float((idx["amount"].tail(120) <= idx["amount"].iloc[-1]).mean())
    return {"adv": row["adv"], "dec": row["dec"], "flat": row["flat"],
            "adv_ratio": row["adv"] / total,
            "amount": row["amount"], "amount_pct": amount_pct}


def index_pe_percentile(name: str = "沪深300") -> dict:
    def fetch():
        return ak.stock_index_pe_lg(symbol=name)
    df = cached(f"pe:{name}", fetch)
    df["日期"] = pd.to_datetime(df["日期"])
    df = df[df["日期"] >= df["日期"].max() - pd.Timedelta(days=3650)]
    col = _pe_column(df)
    series = pd.to_numeric(df[col], errors="coerce").dropna()
    return {"name": name, "pe": float(series.iloc[-1]),
            "pct": float((series <= series.iloc[-1]).mean())}


def _pe_column(df: pd.DataFrame) -> str:
    for exact in ("滚动市盈率", "静态市盈率"):
        if exact in df.columns:
            return exact
    for c in df.columns:
        if c not in ("日期", "指数") and df[c].dtype.kind == "f":
            return c
    raise KeyError(f"未找到市盈率列，实际列：{list(df.columns)}")
```

- [ ] **Step 4: 缓存测试通过**

```bash
.venv/Scripts/python.exe -m pytest tests/test_data_cache.py -q
```
Expected: PASS

- [ ] **Step 5: 真实接口冒烟（一次性，允许失败后修正函数名）**

```bash
.venv/Scripts/python.exe -c "
from quant import data
print('ETF rows:', len(data.etf_daily('510300')))
print('breadth:', {k: round(v,3) if isinstance(v,float) else v for k,v in data.market_breadth().items()})
print('pe:', data.index_pe_percentile('沪深300'))
print('names sample:', list(data.etf_name_map().items())[:3])
"
```
Expected: 4 行都有数据。任一报错：用 `python -c "import akshare as ak; print([n for n in dir(ak) if 'etf_hist' in n or 'index_zh_a_hist' in n or 'index_pe' in n or 'spot_em' in n])"` 核对当前版本的实际函数名，修正 `data.py` 后重跑，直到通过（接口形状变化时同步调整 `_pe_column` / 列名映射）。

- [ ] **Step 6: 全量测试 + Commit**

```bash
.venv/Scripts/python.exe -m pytest -q
git add quant/data.py tests/test_data_cache.py
git commit -m "feat: 数据层（akshare + 当日缓存 + 失效回退）"
```

---

### Task 5: 持仓存取 `quant/store.py`（TDD）

**Files:**
- Create: `quant/store.py`
- Test: `tests/test_store.py`

**Interfaces:**
- Produces:
  - `load_holdings(path: str = "holdings.json") -> pd.DataFrame`（列 code/name/cost/shares，缺文件返回空表）
  - `save_holdings(df: pd.DataFrame, path: str = "holdings.json") -> None`

- [ ] **Step 1: 写失败测试 `tests/test_store.py`**

```python
import pandas as pd
from quant.store import load_holdings, save_holdings


def test_roundtrip(tmp_path):
    p = str(tmp_path / "h.json")
    df = pd.DataFrame([{"code": "510300", "name": "沪深300ETF",
                        "cost": 3.9, "shares": 1000}])
    save_holdings(df, p)
    back = load_holdings(p)
    assert back.iloc[0]["code"] == "510300"
    assert back.iloc[0]["shares"] == 1000


def test_empty_when_missing(tmp_path):
    df = load_holdings(str(tmp_path / "none.json"))
    assert list(df.columns) == ["code", "name", "cost", "shares"]
    assert len(df) == 0
```

- [ ] **Step 2: 确认失败 → 实现 → 通过**

```python
"""持仓的本地 JSON 存取。"""
from pathlib import Path

import pandas as pd

COLS = ["code", "name", "cost", "shares"]


def load_holdings(path: str = "holdings.json") -> pd.DataFrame:
    f = Path(path)
    if not f.exists():
        return pd.DataFrame(columns=COLS)
    return pd.read_json(f, orient="records", dtype=False).reindex(columns=COLS)


def save_holdings(df: pd.DataFrame, path: str = "holdings.json") -> None:
    df.reindex(columns=COLS).to_json(path, orient="records", force_ascii=False, indent=2)
```

```bash
.venv/Scripts/python.exe -m pytest tests/test_store.py -q   # Expected: PASS
git add quant/store.py tests/test_store.py && git commit -m "feat: 持仓本地存取"
```

---

### Task 6: AI 解读 `quant/ai.py`（TDD，可降级）

**Files:**
- Create: `quant/ai.py`
- Test: `tests/test_ai.py`

**Interfaces:**
- Consumes: `EtfSignal`
- Produces:
  - `build_prompt(signals: list, market: dict) -> str`
  - `ai_review(prompt: str, base_url: str, api_key: str, model: str, client_factory=None, timeout: int = 90) -> str`
  - `fallback_review(signals: list, market: dict) -> str`

- [ ] **Step 1: 写失败测试 `tests/test_ai.py`**

```python
from quant.ai import build_prompt, fallback_review
from quant.signals import EtfSignal

SIG = EtfSignal(code="510300", name="沪深300ETF", verdict="加仓", score=3,
                reasons=["收盘在 MA20 上方"], metrics={"ret20": 0.05})


def test_prompt_contains_signal_and_market():
    p = build_prompt([SIG], {"temp": 55.0, "band": "中性"})
    assert "510300" in p and "沪深300ETF" in p
    assert "55.0" in p and "中文" in p


def test_fallback_review_mentions_verdict():
    text = fallback_review([SIG], {"temp": 55.0, "band": "中性"})
    assert "沪深300ETF" in text and "加仓" in text


def test_ai_review_with_fake_client():
    class FakeMsg:
        content = "这是一段解读"
    class FakeResp:
        choices = [type("C", (), {"message": FakeMsg()})()]
    class FakeClient:
        def __init__(self, **kw): pass
        class chat:
            class completions:      # noqa
                @staticmethod
                def create(**kw): return FakeResp()
    out = ai_review("提示词", "http://x", "key", "m", client_factory=FakeClient)
    assert out == "这是一段解读"


from quant.ai import ai_review  # noqa: E402  (置于用例后亦可通过，建议移到文件顶部)
```

（实现时把最后一行 import 合并到文件顶部的 import 块。）

- [ ] **Step 2: 确认失败 → 实现 `quant/ai.py`**

```python
"""AI 解读：OpenAI 兼容 API；未配置时模板降级。"""
import json

from quant.signals import EtfSignal

SYSTEM = ("你是谨慎的中文投资分析助手，只基于给定的规则信号数据做解读，"
          "输出 200-400 字，结构：一句总览 / 机会 / 风险 / 注意点。"
          "必须提示：分析仅供参考，不构成投资建议。")


def build_prompt(signals: list, market: dict) -> str:
    payload = {"market": market,
               "holdings": [{"code": s.code, "name": s.name, "verdict": s.verdict,
                             "score": s.score, "reasons": s.reasons,
                             "metrics": s.metrics} for s in signals]}
    return ("以下是量化规则信号的 JSON 摘要，请用中文写一段今日解读：\n"
            + json.dumps(payload, ensure_ascii=False, indent=2))


def ai_review(prompt: str, base_url: str, api_key: str, model: str,
              client_factory=None, timeout: int = 90) -> str:
    factory = client_factory or (lambda **kw: __import__("openai").OpenAI(**kw))
    client = factory(base_url=base_url, api_key=api_key, timeout=timeout)
    resp = client.chat.completions.create(
        model=model, timeout=timeout,
        messages=[{"role": "system", "content": SYSTEM},
                  {"role": "user", "content": prompt}])
    return resp.choices[0].message.content.strip()


def fallback_review(signals: list, market: dict) -> str:
    m = market or {}
    lines = [f"市场温度 {m.get('temp', '—')}（{m.get('band', '—')}）。今日持仓信号解读："]
    for s in signals:
        lines.append(f"· {s.name}（{s.code}）：{s.verdict}（{s.score:+d}）。"
                     + "；".join(s.reasons[:3]) + "。")
    lines.append("以上由规则自动生成，仅供参考，不构成投资建议。")
    return "\n".join(lines)
```

```bash
.venv/Scripts/python.exe -m pytest tests/test_ai.py -q   # Expected: PASS
git add quant/ai.py tests/test_ai.py && git commit -m "feat: AI 解读（OpenAI 兼容 + 模板降级）"
```

---

### Task 7: Streamlit 界面 `app.py` + 集成验证

**Files:**
- Create: `app.py`

**Interfaces:**
- Consumes: data/signals/risk/store/ai 全部函数

- [ ] **Step 1: 实现 `app.py`**

```python
"""A股持仓参谋 —— 本地量化仪表盘。运行: .venv/Scripts/python.exe -m streamlit run app.py"""
import json
from pathlib import Path

import pandas as pd
import plotly.graph_objects as go
import streamlit as st

from quant import data, risk
from quant.ai import ai_review, build_prompt, fallback_review
from quant.signals import etf_signal, market_temperature, sma, temp_band
from quant.store import load_holdings, save_holdings

AI_CFG = Path("ai_config.json")
DISCLAIMER = "⚠️ 分析仅供参考，不构成投资建议。所有信号基于历史数据的公开规则，不保证未来有效。"

st.set_page_config(page_title="A股持仓参谋", page_icon="📈", layout="wide")


@st.cache_data(ttl=3600)
def _name_map():
    try:
        return data.etf_name_map()
    except Exception:
        return {}


def _close(df):
    return pd.Series(df["close"].values, index=pd.to_datetime(df["date"]))


# ---------- 侧栏 ----------
with st.sidebar:
    st.header("⚙️ 持仓管理")
    holdings = load_holdings()
    edited = st.data_editor(
        holdings, num_rows="dynamic",
        column_config={
            "code": st.column_config.TextColumn("代码", help="ETF 代码，如 510300"),
            "name": st.column_config.TextColumn("名称"),
            "cost": st.column_config.NumberColumn("成本价", min_value=0.0, step=0.001),
            "shares": st.column_config.NumberColumn("份额", min_value=0, step=100),
        }, use_container_width=True)
    if st.button("💾 保存持仓", use_container_width=True):
        save_holdings(edited)
        st.cache_data.clear()
        st.rerun()

    st.divider()
    st.header("🤖 AI 配置")
    cfg = json.loads(AI_CFG.read_text("utf-8")) if AI_CFG.exists() else {}
    base_url = st.text_input("API Base URL", value=cfg.get("base_url", ""),
                             placeholder="https://api.deepseek.com/v1")
    model = st.text_input("模型", value=cfg.get("model", ""), placeholder="deepseek-chat")
    api_key = st.text_input("API Key", value=cfg.get("api_key", ""), type="password")
    if st.button("保存 AI 配置", use_container_width=True):
        AI_CFG.write_text(json.dumps({"base_url": base_url, "model": model,
                                      "api_key": api_key}, ensure_ascii=False))
        st.success("已保存到本地 ai_config.json")

st.info(DISCLAIMER)

tab1, tab2, tab3 = st.tabs(["🌐 市场总览", "💼 我的持仓", "🤖 AI 解读"])

# ---------- 数据 ----------
@st.cache_data(ttl=600)
def _market_snapshot():
    hs300 = data.index_daily("000300")
    breadth = data.market_breadth()
    idx_close = _close(hs300)
    above = idx_close.iloc[-1] > sma(idx_close, 60).iloc[-1]
    temp = market_temperature(breadth["adv_ratio"], breadth["amount_pct"], above)
    pes = []
    for n in ("沪深300", "中证500", "创业板指"):
        try:
            pes.append(data.index_pe_percentile(n))
        except Exception:
            pass
    return hs300, breadth, temp, pes


try:
    hs300, breadth, temp, pes = _market_snapshot()
    stale = hs300.attrs.get("stale", False)
except Exception as e:
    st.error(f"市场数据拉取失败：{e}。请检查网络后点侧栏刷新。")
    st.stop()

if stale:
    st.warning("网络异常，当前展示的是最后一次成功缓存的数据。")

# ---------- 页签1 市场总览 ----------
with tab1:
    c1, c2, c3, c4 = st.columns(4)
    c1.metric("市场温度", f"{temp}", temp_band(temp))
    c2.metric("上涨/下跌家数", f"{breadth['adv']} / {breadth['dec']}")
    c3.metric("两市成交额", f"{breadth['amount'] / 1e12:.2f} 万亿",
              f"120日分位 {breadth['amount_pct']:.0%}")
    c4.metric("沪深300", f"{_close(hs300).iloc[-1]:.2f}",
              f"{(_close(hs300).iloc[-1] / _close(hs300).iloc[-2] - 1):+.2%}")

    g = go.Figure(go.Indicator(mode="gauge", value=temp,
        gauge={"axis": {"range": [0, 100]},
               "bar": {"color": "#666"},
               "steps": [{"range": [0, 30], "color": "#bfe3ff"},
                         {"range": [30, 70], "color": "#e8f5e9"},
                         {"range": [70, 100], "color": "#ffd6d6"}]}))
    g.update_layout(height=260, margin=dict(t=30, b=10))
    st.plotly_chart(g, use_container_width=True)

    if pes:
        st.subheader("主要指数估值（近 10 年 PE 分位）")
        rows = [{"指数": p["name"], "PE": round(p["pe"], 2),
                 "分位": f"{p['pct']:.0%}",
                 "评价": "低估" if p["pct"] < 0.3 else ("高估" if p["pct"] > 0.7 else "合理")}
                for p in pes]
        st.dataframe(pd.DataFrame(rows), use_container_width=True, hide_index=True)

    st.subheader("风险提示")
    items = risk.index_risks(_close(hs300))
    if not items:
        st.success("暂无触发风险规则")
    for it in items:
        (st.error if it.level == "警示" else st.warning)(f"【{it.level}】{it.text}")

# ---------- 页签2 我的持仓 ----------
with tab2:
    holdings = edited if len(edited) else load_holdings()
    if holdings.empty:
        st.warning("侧栏添加 ETF 代码（如 510300、159915、512880），保存后这里出信号。")
    names = _name_map()
    scores = []
    for _, row in holdings.iterrows():
        code = str(row["code"]).strip()
        if not code:
            continue
        try:
            df = data.etf_daily(code)
        except Exception as e:
            st.error(f"{code} 行情获取失败：{e}")
            continue
        sig = etf_signal(_close(df), code, row["name"] or names.get(code, code))
        scores.append(sig.score)
        color = {"加仓": "🟢", "持有": "🟡", "减仓": "🔴"}[sig.verdict]
        with st.container(border=True):
            cc1, cc2, cc3 = st.columns([2, 1, 3])
            cc1.subheader(f"{sig.name}（{code}）")
            cc2.markdown(f"## {color} {sig.verdict}")
            cc3.caption(f"信号分 {sig.score:+d} · 20日动量 {sig.metrics['ret20']:+.1%} · "
                        f"RSI {sig.metrics['rsi14']} · 年化波动 {sig.metrics['ann_vol']:.0%} · "
                        f"距高点回撤 {sig.metrics['dd60']:.1%}")
            st.markdown("  \n".join(f"- {r}" for r in sig.reasons))
            c = _close(df)
            f = go.Figure()
            f.add_trace(go.Scatter(x=c.index, y=c.values, name="净值", line=dict(width=2)))
            f.add_trace(go.Scatter(x=c.index, y=sma(c, 20).values, name="MA20", line=dict(width=1)))
            f.add_trace(go.Scatter(x=c.index, y=sma(c, 60).values, name="MA60", line=dict(width=1)))
            f.update_layout(height=280, margin=dict(t=10, b=10), legend=dict(orientation="h"))
            st.plotly_chart(f, use_container_width=True)
    if scores:
        st.info(f"**仓位参考**：{risk.position_ref(round(sum(scores) / len(scores)), temp)}")

# ---------- 页签3 AI 解读 ----------
with tab3:
    if st.button("✨ 生成本次解读", type="primary"):
        sigs = []
        for _, row in (edited if len(edited) else holdings).iterrows():
            code = str(row["code"]).strip()
            if not code:
                continue
            try:
                sigs.append(etf_signal(_close(data.etf_daily(code)), code,
                                       row["name"] or names.get(code, code)))
            except Exception:
                pass
        market = {"temp": temp, "band": temp_band(temp),
                  "adv": breadth["adv"], "dec": breadth["dec"],
                  "amount_pct": round(breadth["amount_pct"], 3),
                  "valuations": pes}
        prompt = build_prompt(sigs, market)
        with st.spinner("生成中…"):
            try:
                if base_url and api_key and model:
                    text = ai_review(prompt, base_url, api_key, model)
                else:
                    text = fallback_review(sigs, market)
                    st.caption("未配置 AI API，当前为模板解读。")
                st.markdown(text)
            except Exception as e:
                st.error(f"AI 调用失败：{e}")
                st.markdown(fallback_review(sigs, market))
        with st.expander("查看发送给 AI 的数据"):
            st.code(prompt, language="json")
```

- [ ] **Step 2: 全量测试**

```bash
.venv/Scripts/python.exe -m pytest -q
```
Expected: 全部 PASS

- [ ] **Step 3: 启动并浏览器验证**

```bash
.venv/Scripts/python.exe -m streamlit run app.py --server.headless true
```
浏览器打开 http://localhost:8501 检查：免责声明显示；市场总览有温度计/估值/风险提示；侧栏录入 510300 → 保存 → 持仓页出现信号卡与图表；AI 页模板解读可用。任何渲染报错按堆栈修 `app.py` 后刷新。

- [ ] **Step 4: Commit**

```bash
git add app.py && git commit -m "feat: Streamlit 仪表盘"
```

---

## 交付清单（对照 spec 验收）

- [ ] pytest 全绿
- [ ] 浏览器三页签可用、持仓可增删保存
- [ ] 无 key 降级解读可用（有 key 时由用户自测）
- [ ] 免责声明常显
