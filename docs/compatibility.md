# Caudex 0.1 格式兼容性

## 调查基线

- OneNote 使用 [onenote_parser 2.1.0](https://docs.rs/onenote_parser/2.1.0/onenote_parser/)，发布源码提交 [727389a](https://github.com/msiemens/onenote.rs/tree/727389a674665dc07e0c31818cd4b54b9c684)。同时检查了上游测试样本、[MS-ONE](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-one/) 和 [MS-ONESTORE](https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-onestore/)。
- SpeedyNote 稳定版 [1.6.3 / d4c5906](https://github.com/alpha-liu-01/SpeedyNote/tree/d4c5906ab818e4476607f3515744001c97651325) 与测试应用一致。对照了 [main / f2e287e](https://github.com/alpha-liu-01/SpeedyNote/tree/f2e287e5f3c4b020b4b68603950ca757cc4f6d1d) 的读写、绘制和归档代码。主分支更改了原子保存及橡皮擦判定，下面使用的版本 3 字段一致。

| Feature | OneNote extraction | SpeedyNote representation | Conversion fidelity | Limitations |
| --- | --- | --- | --- | --- |
| 笔记本、分组、分区 | 公开，`Notebook::entries`、`SectionEntry` | 输出目录、分区级分页文档 | Approximate | SpeedyNote 无对应的文件内分区树。 |
| 页面标题和时间 | 公开，`page::Page` | 无限画布文档名和 ISO 时间，分页书签标签 | Approximate | 分页文档只有文档级创建、修改时间。原数据见报告。 |
| 顺序和子页面 | 公开，`Section::page_series`、`Page::level` | 带序号的文件名或 `page_order` | Approximate | 子页级别可从报告恢复。 |
| 画布范围、纸张和背景 | 公开高度及对象偏移。底层有宽度和页面样式，公开 API 未提供 | Edgeless 全局坐标或分页大小 | Approximate | 分页宽度由内容估算，采用白底。 |
| 笔迹、分组 | 公开，`Ink::ink_strokes`、`child_groups` | 可擦除的 `VectorStroke`、`VectorLayer` | Approximate | 组用于定位，SpeedyNote 无对应笔迹组。 |
| 采样点和顺序 | 公开，`InkStroke::path` | `points` 数组与瓦片局部坐标 | Lossless | 支持范围内按原序积累增量并转换单位。跨瓦片增加交点。 |
| 压感 | 2.1.0 的上游公开 API 只保留 X/Y。本地扩展按 Tablet PC NormalPressure GUID 解码第三通道，保留原始整数 | `thickness × p` | Approximate | 归一化后的压力通过线宽曲线映射。忽略压感或整笔缺少采样时用基础宽度，个别缺失点也按基础宽度绘制。 |
| 倾斜和时间 | 底层采样维度可描述其他通道，尚未验证源文件中的单位与时基 | 可选 `t`，无倾斜字段 | Unsupported | IR 保持缺失。额外通道会计入报告。 |
| 颜色与笔宽 | 公开，`color` / `width` / `height` / `transparency` | QColor ARGB、`thickness` | Approximate | 非圆笔尖以单宽度近似。绘制颜色编码见说明。 |
| 荧光笔与橡皮擦历史 | 透明度公开。RasterOperation 由本地解析器扩展暴露。擦除历史未验证 | 半透明矢量笔迹。目标支持擦除 | Approximate | 仅模拟透明度，交叠和分段接缝可能偏深。 |
| 笔迹变换 | 解析器已应用 `InkScalingX/Y`。公开偏移。通用矩阵未验证 | 目标点坐标 | Approximate | 本地修复 2.1.0 将纵向比例读取成横向比例的问题。 |
| 图片、位置、裁剪与 OCR | 公开数据流、偏移、尺寸和 OCR。裁剪未验证 | `ImageObject` 和 `assets/images` | Approximate | 支持的位图保留原字节。裁剪仍待验证。检测到的链接、OCR 和替代文本列入报告。 |
| 图形与矢量图 | 手绘路径可读。独立的几何形状、SVG 和 EMF 图元尚无转换逻辑 | 原生笔迹、可读取的位图预览或附件 | Approximate / Unsupported | 图形的填充、控制点、图层等原生结构未迁移。可读取的原图片字节会作为附件保留。 |
| 富文本 | 公开字符串、段落、UTF-16 样式区间、链接及行内对象 | 可编辑 `TextBoxObject` | Approximate | 保留大纲锚点、字号、空行、缩进和常见强调样式。文本框按段落设置字体、字号和主颜色，行宽和段落高度按源尺寸估算。缺失字体由 SpeedyNote 的字体引擎替换。 |
| 表格、列表、数学 | 公开表格行列、列表标记和数学对象 | 文本框与独立对象 | Approximate | 表格网格与列表编号语义缺失。公式排版未实现。 |
| 打印输出与附件 | 公开位图、`displayed_page_number` 和附件数据流 | 位图对象或资源目录 | Approximate | 不建立 PDF 背景关联。原附件可从包内取回。 |
| 外部和内部链接 | 公开文本链接、图片 URL、页面目标 ID | 有 `LinkObject`，迁移尚未实现 | Unsupported | 报告标明链接损失。 |
| 手写识别 | 公开 `Page::ink_recognition` | 有 OCR 缓存与文本对象 | Unsupported | 不将识别结果伪装成原文字。 |
| 加密与未知对象 | 无解密 API。底层部分错误会标记疑似加密。已知但未实现 JCID 可返回 `Unknown` | 无可用转换 | Unsupported | 显示解析错误。将未知对象和解析警告列入报告。 |

## SpeedyNote 文件格式依据

- [Document.cpp](https://github.com/alpha-liu-01/SpeedyNote/blob/v1.6.3/source/core/Document.cpp) 的 `saveToBundle`、`loadFromBundle`、`saveTile` 及 `loadTileFromDisk` 定义 `document.json`、空 `.snb_marker`、`pages/<uuid>.json` 和 `tiles/<x>,<y>.json`。瓦片为 1024×1024，索引是 `"x,y"` 字符串数组。负坐标按 floor 归属。瓦片层 ID 必须对应 manifest 层 ID。分页文件由 `page_order` 和 `page_metadata` 索引。
- [VectorStroke.h](https://github.com/alpha-liu-01/SpeedyNote/blob/v1.6.3/source/strokes/VectorStroke.h)、[StrokePoint.h](https://github.com/alpha-liu-01/SpeedyNote/blob/v1.6.3/source/strokes/StrokePoint.h) 和 [VectorLayer.h](https://github.com/alpha-liu-01/SpeedyNote/blob/v1.6.3/source/layers/VectorLayer.h) 定义了 ID、颜色、宽度、压力和顺序。UUID 字符串不带花括号。目标不持久化笔刷种类、分段组 ID 或变换矩阵。
- [Page.cpp](https://github.com/alpha-liu-01/SpeedyNote/blob/v1.6.3/source/core/Page.cpp) 保存图层、背景、PDF 页、书签和对象。对象有独立 ID、`zOrder` 和层关联。[ImageObject.cpp](https://github.com/alpha-liu-01/SpeedyNote/blob/v1.6.3/source/objects/ImageObject.cpp) 将原始资源存为 `assets/images/<SHA-256>.<ext>`。[TextBoxObject.cpp](https://github.com/alpha-liu-01/SpeedyNote/blob/v1.6.3/source/objects/TextBoxObject.cpp) 定义画布文字。Markdown 笔记是独立的笔记侧栏资源。OCR、缩略图和缓存可省略。
- [NotebookExporter.cpp](https://github.com/alpha-liu-01/SpeedyNote/blob/v1.6.3/source/sharing/NotebookExporter.cpp) 和 [NotebookImporter.cpp](https://github.com/alpha-liu-01/SpeedyNote/blob/v1.6.3/source/sharing/NotebookImporter.cpp) 使用 miniz。ZIP 中有一个顶层 `.snb` 路径前缀，可使用 Deflate。SpeedyNote 导出会省略隐藏标记，导入以 `document.json` 验证内容。

## 设计及实现顺序

IR 坐标为 96 DPI 逻辑像素，精度 f64，原点在页左上角，x 向右、y 向下。先解码点增量与解析器缩放，再将 HIMETRIC 乘以 96/2540，最后叠加以半英寸为单位的父级位置（每单位 48 px）。无坐标的轮廓项按段落顺序近似布局。颜色以常见 OneNote 笔迹的低字节 R、高字节 B 顺序解释，透明度由单独的字段映射。荧光笔和特殊混合操作仍是近似。压力通道的增量解码、范围和对应 GUID 已与实际样本以及另一实现对照。[解析器墨迹格式调查](https://github.com/msiemens/onenote.rs/wiki/Ink-Object-Format) · [inkterop 的实测格式记录](https://cable729.github.io/inkterop/docs/formats/onenote/)

对齐同一页截图后，普通笔的实测线宽接近 `基础宽度 × (0.25 + 1.5 × 归一化压力)`。这个关系也用于 WPF 的兼容墨迹渲染。SpeedyNote 以 `thickness × p` 绘制，所以转换器同时调整基础宽度和输出的 `p`，让笔画保持可编辑。特殊笔锋、纹理以及 OneNote 深色模式的调色仍有显示差异。[WPF StrokeNodeIterator](https://source.dot.net/PresentationCore/MS/Internal/Ink/StrokeNodeEnumerator.cs.html) · [OneNote 深色模式](https://support.microsoft.com/en-us/onenote/turn-dark-mode-on-or-off-in-onenote)

先验证真实节文件和矢量页，再增加图片、文本、附件、层级和报告。Edgeless 按源页面生成文档，分页按分区聚合。目标端按几何交点拆分长笔迹，不复制整段线。目标的圆端帽可能在透明分段的接缝处叠色，因此计入有损转换。目录和归档共用序列化。最后用应用打开、导入并测试原生编辑。


## 验证记录

- 用户样本 `test.one` 共 5 页、6,278 条源笔迹和 348,991 个采样点。其中 348,983 个点携带压感。11 条笔迹有少数点超过源通道声明的压力上限，输出按上限截取。输入文件转换前后的 SHA-256 一致。
- 用指定 SpeedyNote 1.6.3 导入了 1 个分页 SNBX 和 5 个无限画布 SNBX。打开了原生分页 SNB 和导入的无限画布，在窗口中核查了文字及笔迹。应用从分页 SNB 成功渲染出 5 页 PDF。Caudex 生成的同名分页 SNB 和 SNBX 的有效载荷逐文件一致。
- 使用 SpeedyNote 1.6.3 的 `VectorLayer::fromJson`、`strokesAtPoint`、`removeStroke` 以及 `toJson`，对分页样本和无限画布瓦片执行了命中、擦除、重新加载。笔迹数分别由 1 变为 0、由 411 变为 410，并核对了读得的压力值。GUI 打开和原生擦除逻辑单独验证。
- 使用上游样本验证了非等比缩放、图片、原附件和多级分区。使用同一份上游笔记本制作 CAB 后，`.onepkg` 与原 `.onetoc2` 均读取了 6 页。另用 108 MiB 的 `Large Desktop.one` 检查了按需读取，识别出 8 个图像和 5 个附件。[onenote.rs 测试样本](https://github.com/msiemens/onenote.rs/tree/0f4c8417c8b0c1773096ca241918910157abbfe3/crates/parser/tests/samples)
- 自动化测试覆盖负坐标、角点、跨越多个瓦片的长线、颜色及透明度、压感缺失、位图、文字顺序和附件路径。SpeedyNote 集成脚本还检查输出已存在时的拒绝行为、严格模式及同名载荷一致性。
- 用同一份多分区样本再次验证了 4 个分区、6 页全部导入 SpeedyNote。用 SpeedyNote 1.6.3 的笔迹渲染器，对齐了「二极管」页的 OneNote 截图，并统一两边的显示调色以单独比较线宽。修正后，截图可见区域的红色笔画覆盖面积从原图的约 47% 到约 97%，蓝色从约 46% 到约 97%。修正版归档通过实际导入及原生擦除测试。
- 文本为主的「初一题型区」分区读取了 24 页。使用 SpeedyNote 的 `TextBoxObject` 在画布上逐页渲染并对照「标题」页的截图，检查锚点、字号、强调和段落间距。SpeedyNote 1.6.3 的 PDF 导出路径会省略画布文本框，画布渲染与原生归档用于本次文字验证。[SpeedyNote 的文本框绘制](https://github.com/alpha-liu-01/SpeedyNote/blob/v1.6.3/source/objects/TextBoxObject.cpp#L740-L835)

### 复现原生擦除测试

用 SpeedyNote 1.6.3 源码目录中的头文件和 Qt 6.9.3 Frameworks 编译测试程序。Apple Silicon 上，如果 Qt 头文件需要显式声明 `__yield`，加入 `-include arm_acle.h`。

```sh
qt_lib=/path/to/qt/6.9.3/macos/lib
speedy_src=/path/to/SpeedyNote-v1.6.3
clang++ -std=c++20 -I "$speedy_src" \
  -I "$qt_lib/QtCore.framework/Headers" \
  -I "$qt_lib/QtGui.framework/Headers" \
  -F "$qt_lib" -framework QtCore -framework QtGui \
  -Wl,-rpath,"$qt_lib" tests/speedynote-erase.cpp -o /tmp/caudex-erase-check
/tmp/caudex-erase-check '/path/to/notes.snb/pages/page-uuid.json'
/tmp/caudex-erase-check '/path/to/edgeless.snb/tiles/0,0.json'
```
