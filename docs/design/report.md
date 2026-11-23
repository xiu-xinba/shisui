# 拾穗前端整合 · Market Almanac

## 1.3.7 边框修复

- 候选包：target/release dist 137-attempt-20/Shisui-Setup-1.3.7.exe
- 大小：24,824,114 字节
- SHA256：c7ae5f2fa27748d7dffdaf83b093468f127d924a5aacbac30200ab477593e360
- 内嵌主程序 SHA256：feb80c5df6700cd1c309a71dd0acb44555a6d4b26111ae9a4682553a79203cb8
- 构建提交：18dc28209dbe89a8fca6614ddaa3758e7c4119be
- 修复：Windows 11 DWM caption/border/text 三处颜色随主题切换；浅色骨白、深色墨色。
- 证据：docs/design/border-light-window.png、border-dark-window.png（真实桌面截图，含原生窗口边框）。
- 已发布到本机更新目录；旧 1.2.30 保留。

## 1.3.6 补丁

- 候选包：target/release dist 136-attempt-19/Shisui-Setup-1.3.6.exe
- 大小：24,827,925 字节
- SHA256：8c3fd45d224cd91b63ca0870bea1bd1b455dcd607825ae63d246fca6b028ab00
- 内嵌主程序 SHA256：b91c46cab3d1ad594fa278a603bb10a0cef49a37e74426c0b0b9b357d65e5171
- 构建提交：e937c50f28a57a3215ab255bdfdc459778d1f86b
- 已发布到本机更新目录；已安装 1.3.5 可检查到 1.3.6；旧 1.2.30 保留。

## 1.3.5 收尾

- 候选包：target/release dist 135-attempt-18/Shisui-Setup-1.3.5.exe
- 大小：24,824,001 字节
- SHA256：09f10017ccad0b82b7717eb5631d69368e2cee3520e1e5a71c70e88f02ff8e01
- 内嵌主程序 SHA256：0834c2970492cc4fe3ea91750c900b0c7458d027b58510e55740cea2f221c2b7
- 构建提交：534f678ebd9a3df9b4b2bda4e7a53821998422da
- 已发布到本机更新目录；旧 1.2.30 包保留。

- 总览/持仓页头改为数据日期与数量印章，减少对顶栏日期的依赖。
- 额度卡取消同行等高，内容少的卡片不再被拉出大片空白。
- 统一 180ms 状态过渡与 narrow/wide 断点；浅色骨白主题同步。
- 品牌图标、Tauri 图标与 asset 目录更新。
- 验证：Rust 195 / Node 58 通过；1.3.5 当前源码在 2560×1369、深/浅色、总览/持仓/研判/设置真实运行截图。
- 仍待：1280/980 的独立 Tauri 窗口尺寸矩阵、完整键盘/读屏回归、1.3.5 实机安装。

- 版本：1.3.4
- 构建提交：1af89ff2d07bd88315d07cd99458f5a27689e935
- 设计文档：PRODUCT.md / DESIGN.md / UX-CONTRACT.md / .impeccable/surfaces/overview.md
- 实现：src/redesign.css（最后加载的视觉整合层）+ src/index.html 日期轨 + src/app.js 日期同步
- 安装包：target/release dist 134-attempt-17/Shisui-Setup-1.3.4.exe
- SHA256：24a46dfce15923cef694862d46daf79f31625b7413ae1d0636932b4dc51c5074
- 内嵌主程序 SHA256：09eba703bcaecf8be13dde40ad0e0817c15661db117b4cafb5e2ceb819b3c552

## 设计决策

- 采用 **Market Almanac / 市场通书**：日期轨 + 墨/骨白/朱砂 + 衬线题名 + 无衬线数据 + 账簿式横线。
- 旧暖棕 iOS 卡片壳退役；所有现有工作流、术语、数据语义和红涨绿跌保留。
- 视觉只接管类型、调色、密度和一个签名动作（日期轨/每日条目），导航、表格、表单、弹层保持标准桌面产品控件。
- 2px 直边替代 16-20px 圆角与光晕；下划线页签替代分段胶囊；表格横线替代卡片堆叠。

## 外部参考

- Linear 的 UI 重设计：更安静的界面、原生感、密集但有序；https://linear.app/now/how-we-redesigned-the-linear-ui
- Stripe Merchant Dashboard：统一信息架构与设计系统迁移；https://mattstromawn.com/projects/stripe-dashboard/
- Vercel Geist：令牌、类型、颜色与组件的一体化；https://vercel.com/geist/introduction
- shadcn/ui Dashboard：熟悉的应用壳与可组合区块；https://ui.shadcn.com/examples/dashboard
- Tremor：数据密集仪表盘的图表/卡片语言；https://tremor.so/
- Bloomberg Terminal 颜色可访问性：语义色先于装饰；https://www.bloomberg.com/company/stories/designing-the-terminal-for-color-accessibility

## 已落地

- 侧栏：56px 日期轨（年/日/月/周，取市场交易日）+ 252px 导航；900px 以下收为图标轨。
- 顶栏/页头：52px 顶栏、38px 衬线题名、朱砂日期印章、72ch 副标题、直边按钮。
- 总览：组合概览/关注列表/市场快照/市场证据；980px 单列；横线与 tabular 数字。
- 持仓：账簿式表头/行、搜索、排序、380px 详情面板；2px 直边。
- 研判：下划线页签、衬线节题、证据横线；研报工作台统一按钮。
- 设置/额度：190px 分区导航（980px 横排）、直边面板、3px 直边额度条。
- 更新：更新卡/进度/验签状态沿用新令牌；移除旧蓝色 pill 与焦点框伪影。
- 浅色主题：骨白纸面/墨字/朱砂，完整可用。

## 验证

- 1280×820 深色总览、持仓、研判、设置、更新面板截图。
- 1280×820 浅色总览。
- 980×760 总览与设置（日期轨保留、总览单列、设置导航横排）。
- 真实数据运行（隔离 WebView2 用户目录），不是静态 mock。
- Impeccable detector：[]（无机械问题）。
- Rust/Node 回归沿用 195/58；本改动仅 CSS/HTML/一行日期同步，未改数据路径。

## 证据

- docs/design/before-*.png（改造前）
- docs/design/final-1.3.4-overview-1280x820.png
- docs/design/final-1.3.4-settings-1280x820.png
- docs/design/final2-holdings-1280x820.png
- docs/design/final2-research-1280x820.png
- docs/design/final-overview-light-1280x820.png
- docs/design/final-overview-980x760.png
- docs/design/after-update-1280x820.png

## 未完成 / 风险

- 未做 1440/宽屏与系统 DPI 矩阵；未做完整键盘/读屏回归。
- 更新面板截图为受控 info + 生产渲染入口（UI_MOCK）；真实 1.3.3→1.3.4 点击安装未在本机执行。
- 额度卡仍保留各提供商品牌色（蓝/绿/紫），与朱砂主色并存；这是有意的功能识别色，但需独立评审是否进一步统一。
- 决策页已打开但未收到选择；按 concept-seed 的 assigned index 4 构建 Market Almanac，用户仍可在后续轮次改选 Quiet Ledger/Route Wallet。
