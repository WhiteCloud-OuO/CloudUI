# Third-Party Notices

Cloud UI 自身代码使用 MIT No Attribution（MIT-0），见根目录 [LICENSE](LICENSE)。

本文件列出随 Cloud UI 一起分发或构建的第三方组件及其许可证。当前覆盖 **HEIF / HEIC 解码与色彩管理链路**：`heic-decoder`、`qcms` 及其传递依赖。仓库里的其他第三方依赖（`image`、`tiny-skia`、`resvg`、`windows` 等）仍按各自 crate 的许可证使用；后续可以把全量依赖清单扩展到这里。

## HEIF / HEIC 解码与色彩管理

| 组件 | 版本 | 许可证 | 版权声明 |
|---|---|---|---|
| `heic-decoder` | 0.1.1 | MIT OR Apache-2.0 | Copyright (c) 2026 heic-decoder-rust contributors |
| `rayon` | 1.12.0 | MIT OR Apache-2.0 | Copyright (c) 2010 The Rust Project Developers |
| `rayon-core` | 1.13.0 | MIT OR Apache-2.0 | Copyright (c) 2010 The Rust Project Developers |
| `crossbeam-deque` | 0.8.8 | MIT OR Apache-2.0 | Copyright (c) 2019 The Crossbeam Project Developers |
| `crossbeam-epoch` | 0.9.21 | MIT OR Apache-2.0 | Copyright (c) 2019 The Crossbeam Project Developers |
| `crossbeam-utils` | 0.8.23 | MIT OR Apache-2.0 | Copyright (c) 2019 The Crossbeam Project Developers |
| `either` | 1.19.0 | MIT OR Apache-2.0 | Copyright (c) 2015 |
| `thiserror` | 2.0.21 | MIT OR Apache-2.0 | 上游 `LICENSE-MIT`（未单独列出） |
| `thiserror-impl` | 2.0.21 | MIT OR Apache-2.0 | 上游 `LICENSE-MIT`（未单独列出） |
| `proc-macro2` | 1.0.107 | MIT OR Apache-2.0 | 上游 `LICENSE-MIT`（未单独列出） |
| `quote` | 1.0.47 | MIT OR Apache-2.0 | 上游 `LICENSE-MIT`（未单独列出） |
| `syn` | 3.0.9 | MIT OR Apache-2.0 | 上游 `LICENSE-MIT`（未单独列出） |
| `unicode-ident` | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | 上游 `LICENSE-MIT`；Unicode 部分见下 |
| `qcms` | 0.3.0 | MIT | Copyright (C) 2009 Mozilla Foundation；Copyright (C) 1998-2007 Marti Maria |

### 许可证选择

`heic-decoder` 及其 HEVC 解码依赖均为 `MIT OR Apache-2.0`；`qcms` 为 MIT。本项目按 **MIT** 选项使用双许可组件，没有按 Apache-2.0 选项主张权利，也没有修改这些组件自身的许可证。

`unicode-ident` 的许可证是 `(MIT OR Apache-2.0) AND Unicode-3.0`：本项目选择 MIT 选项，同时保留下面的 Unicode-3.0 声明。

### HEVC 专利提示

本项目保留 HEVC 编码 HEIF（HEIC）的解码能力。MIT / Apache-2.0 只授予代码版权许可，**不包含 HEVC 专利许可**；HEVC 可能涉及 MPEG LA、HEVC Advance、Via LA 等专利池。分发或商用包含 HEVC 解码功能的二进制前，请自行评估专利许可。

### MIT License

以下 MIT 文本适用于本文件中所有选择 MIT 选项的组件；各组件的版权声明见上表。

```text
MIT License

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

### Unicode License V3

```text
UNICODE LICENSE V3

COPYRIGHT AND PERMISSION NOTICE

Copyright © 1991-2023 Unicode, Inc.

NOTICE TO USER: Carefully read the following legal agreement. BY
DOWNLOADING, INSTALLING, COPYING OR OTHERWISE USING DATA FILES, AND/OR
SOFTWARE, YOU UNEQUIVOCALLY ACCEPT, AND AGREE TO BE BOUND BY, ALL OF THE
TERMS AND CONDITIONS OF THIS AGREEMENT. IF YOU DO NOT AGREE, DO NOT
DOWNLOAD, INSTALL, COPY, DISTRIBUTE OR USE THE DATA FILES OR SOFTWARE.

Permission is hereby granted, free of charge, to any person obtaining a
copy of data files and any associated documentation (the "Data Files") or
software and any associated documentation (the "Software") to deal in the
Data Files or Software without restriction, including without limitation
the rights to use, copy, modify, merge, publish, distribute, and/or sell
copies of the Data Files or Software, and to permit persons to whom the
Data Files or Software are furnished to do so, provided that either (a)
this copyright and permission notice appear with all copies of the Data
Files or Software, or (b) this copyright and permission notice appear in
associated Documentation.

THE DATA FILES AND SOFTWARE ARE PROVIDED "AS IS", WITHOUT WARRANTY OF ANY
KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT OF
THIRD PARTY RIGHTS.

IN NO EVENT SHALL THE COPYRIGHT HOLDER OR HOLDERS INCLUDED IN THIS NOTICE
BE LIABLE FOR ANY CLAIM, OR ANY SPECIAL INDIRECT OR CONSEQUENTIAL DAMAGES,
OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS,
WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION,
ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THE DATA
FILES OR SOFTWARE.

Except as contained in this notice, the name of a copyright holder shall
not be used in advertising or otherwise to promote the sale, use or other
dealings in these Data Files or Software without prior written
authorization of the copyright holder.
```
