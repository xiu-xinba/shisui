# 拾穗设计系统

市场通书是 A 股与 ETF 投资者的日常工作面。麦穗标识、墨色与骨白底、朱砂强调色和日期轨构成识别。中文题名用宋体字族，控件和数值用系统无衬线字族。

应用标识以细金圈围合暖灰色的手、亮金麦穗和土褐色田地。手和麦穗贴近圆环处沿金圈内缘裁切。田地带斜向犁沟，上沿水平，下缘填满圆环内侧的底部圆弧。圈内留白及圈外透明。左栏和页面图标共用 `src/assets/shisui-icon.png`，Windows 安装与运行使用 `src-tauri/icons/` 下同一图稿导出的 PNG 和多尺寸 ICO。以 1024 px 的 `src-tauri/icons/icon.png` 为基准检查图案细节，并核对 16–36 px 在深浅背景上的握姿、穗形和田垄。

## 令牌与组件归属

运行时令牌由 `src/styles.css` 定义。深浅主题共用语义变量。`src/app.js` 在切换主题时读取这些变量，为 ECharts 提供轴线、图例、点位线、涨跌和提示框颜色。

| 用途 | 令牌 | 深色 / 浅色 |
| --- | --- | --- |
| 页面 / 面板 | `--bg`、`--surface`、`--surface-2` | `#13110e` / `#eee4d0`，`#191612` / `#f5ecdb`，`#211d18` / `#e8dcc6` |
| 正文 / 次级 / 辅助字 | `--label`、`--label-2`、`--label-3` | `#f0e7d6` / `#211a12`，`#c8bca9` / `#4e4436`，`#aa9d8a` / `#6b5b47` |
| 朱砂按钮 / 文字强调 | `--primary`、`--accent-ink` | `#a83d29` / `#9b3423`，`#ef927d` / `#912e20` |
| 涨跌与语义色 | `--red`、`--green`、`--orange`、`--blue` | `#e48371` / `#9f3021`，`#92ae8b` / `#386743`，`#ddb468` / `#7b4c13`，`#94b2bb` / `#315d6a` |
| 间距与形状 | `--space-1…6`、`--radius-control` / `--radius-pill` / `--radius-panel` | 4、8、12、16、24、32 px，控件、标签与面板统一 2 px |
| 字号 | `--font-title`、`--font-body`、`--font-aux` | 页题 34 / 30 / 28 px，正文 14 px，辅助 12 px |

`src/layout.css` 负责应用外壳、页头、指标账簿、持仓表格与设置布局。`src/research.css` 负责研判页签、证据列表、研报及录入区。`src/quota.css` 定义额度卡和额度条。通用按钮、输入、弹层和焦点使用共享令牌。交互状态见 [UX 契约](../UX-CONTRACT.md)。

## 阅读顺序

- **总览。** 一条组合账簿汇总市值、可计算浮盈及技术观察覆盖。工作区左列放持仓关注，右列放市场关键证据，下方为完整市场证据卡片。关注项按标的去重并打开相应详情。860 px 及以下按组合、关注、市场关键证据、完整市场证据叠放。口径与逐源日期在页尾展开。
- **持仓。** 页头汇集导入、AI 解读与添加操作，后接汇总与可展开的组合审阅。账簿工具栏含搜索、清除和结果数。原生表格数值右对齐，表内滚动配固定表头。宽窗详情停靠，窄窗使用模态工作面。
- **研判。** 市场研判保留六个证据分区。研报工作台按市场、组合、个股选择范围，先冻结证据再生成，随后核对、保存或导出。证据行可读到来源、日期、状态及样本，研报引用可定位条目。
- **设置。** 分区导航和内容使用清楚的边界。小窗口的分区横排，控件可随空间换行。额度条结合文字与语义色。

## 窗口与状态

- 导航轨宽 216 px，通过底部按钮手动切换为 56 px 折叠态（不随窗口宽度自动折叠），折叠状态保留各项可访问名称与 `title`；内含随交易日更新的日期轨。
- 980 px 及以下：研判双/三列、研报工作台与额度双列（`quota-grid`）变单列；860 px 及以下：总览工作区、每日研判三卡与罗盘列表变单列，设置分区导航转为顶部横向滚动；持仓详情以 1280 px 为模态与停靠分界。
- 加载、错误、上次数据、明确缺失和空列表都有文字反馈。数据日期无法确定时，日期轨显示「未获取」。
- 焦点使用高对比轮廓。紧凑模式压缩行距，系统及本地减少动态效果偏好作用于过渡和图表。

## 设计参考

- 表格的搜索、排序和工具栏参考 [IBM Carbon 数据表](https://www.carbondesignsystem.com/building-blocks/core/components/data-table/guidelines)。
- 账簿与可关闭的详情面板参考 [PatternFly 主从布局](https://www.patternfly.org/patterns/primary-detail/design-guidelines/)。
- 监测数据和研报按任务组织，参考 [开源 Grafana 的面板分组](https://grafana.com/docs/grafana/latest/visualizations/dashboards/build-dashboards/create-dashboard/dashboard-groupings/)。
- 窄窗持久导航参考 [Windows NavigationView](https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/navigationview)。
