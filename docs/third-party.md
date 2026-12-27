# 第三方组件

[返回首页](../README.md) · [构建与验证](build.md)

MiConnect 自有代码采用 [MITNC 1.1](../LICENSE)。第三方组件保留各自的版权和许可条款。

- 客户端使用 GPUI、tray-icon 和 Windows API 实现界面及系统集成，使用 Tokio 等库处理异步任务。
- 压缩包处理使用 zip 和 sevenz-rust2。仓库随附 [7z 相关 Apache 2.0 许可文本](Apache-2.0-7z.txt)。
- 构建工具使用 resvg 和 embed-resource 生成并嵌入图标资源。
- 小米电脑管家、互联服务、账号组件、驱动和相关商标归相应权利人所有。请通过授权渠道获取原厂组件。本项目的许可不授予重新分发原厂组件的权利。

## Windows x64 依赖清单

下表根据 [Cargo.lock](../Cargo.lock) 对应的 Windows MSVC 依赖元数据整理，包含构建依赖。链接指向各版本的源码，可查看其许可和版权声明。更新依赖时请同步复核。发布二进制时，应按所用组件的要求附带相应许可和声明。

| 包 | 版本 | 声明的许可证 |
| --- | --- | --- |
| [accesskit](https://docs.rs/crate/accesskit/0.24.1/source/) | 0.24.1 | MIT OR Apache-2.0 |
| [accesskit_consumer](https://docs.rs/crate/accesskit_consumer/0.38.0/source/) | 0.38.0 | MIT OR Apache-2.0 |
| [accesskit_windows](https://docs.rs/crate/accesskit_windows/0.34.0/source/) | 0.34.0 | MIT OR Apache-2.0 |
| [adler2](https://docs.rs/crate/adler2/2.0.1/source/) | 2.0.1 | 0BSD OR MIT OR Apache-2.0 |
| [aho-corasick](https://docs.rs/crate/aho-corasick/1.1.5/source/) | 1.1.5 | Unlicense OR MIT |
| [aligned](https://docs.rs/crate/aligned/0.4.3/source/) | 0.4.3 | MIT OR Apache-2.0 |
| [aligned-vec](https://docs.rs/crate/aligned-vec/0.6.4/source/) | 0.6.4 | MIT |
| [allocator-api2](https://docs.rs/crate/allocator-api2/0.2.22/source/) | 0.2.22 | MIT OR Apache-2.0 |
| [anyhow](https://docs.rs/crate/anyhow/1.0.105/source/) | 1.0.105 | MIT OR Apache-2.0 |
| [arg_enum_proc_macro](https://docs.rs/crate/arg_enum_proc_macro/0.3.4/source/) | 0.3.4 | MIT |
| [arrayref](https://docs.rs/crate/arrayref/0.3.9/source/) | 0.3.9 | BSD-2-Clause |
| [arrayvec](https://docs.rs/crate/arrayvec/0.7.9/source/) | 0.7.9 | MIT OR Apache-2.0 |
| [as-slice](https://docs.rs/crate/as-slice/0.2.1/source/) | 0.2.1 | MIT OR Apache-2.0 |
| [async-channel](https://docs.rs/crate/async-channel/2.5.0/source/) | 2.5.0 | Apache-2.0 OR MIT |
| [async-task](https://docs.rs/crate/async-task/4.8.0/source/) | 4.8.0 | Apache-2.0 OR MIT |
| [autocfg](https://docs.rs/crate/autocfg/1.5.2/source/) | 1.5.2 | Apache-2.0 OR MIT |
| [av-scenechange](https://docs.rs/crate/av-scenechange/0.14.1/source/) | 0.14.1 | MIT |
| [av1-grain](https://docs.rs/crate/av1-grain/0.2.5/source/) | 0.2.5 | BSD-2-Clause |
| [avif-serialize](https://docs.rs/crate/avif-serialize/0.8.9/source/) | 0.8.9 | BSD-3-Clause |
| [backtrace](https://docs.rs/crate/backtrace/0.3.77/source/) | 0.3.77 | MIT OR Apache-2.0 |
| [base64](https://docs.rs/crate/base64/0.23.1/source/) | 0.23.1 | MIT OR Apache-2.0 |
| [bit_field](https://docs.rs/crate/bit_field/0.10.4/source/) | 0.10.4 | MIT OR Apache-2.0 |
| [bitflags](https://docs.rs/crate/bitflags/2.13.2/source/) | 2.13.2 | MIT OR Apache-2.0 |
| [bitstream-io](https://docs.rs/crate/bitstream-io/4.10.0/source/) | 4.10.0 | MIT/Apache-2.0 |
| [built](https://docs.rs/crate/built/0.8.1/source/) | 0.8.1 | MIT |
| [bumpalo](https://docs.rs/crate/bumpalo/3.20.4/source/) | 3.20.4 | MIT OR Apache-2.0 |
| [bytemuck](https://docs.rs/crate/bytemuck/1.25.2/source/) | 1.25.2 | Zlib OR Apache-2.0 OR MIT |
| [bytemuck_derive](https://docs.rs/crate/bytemuck_derive/1.12.1/source/) | 1.12.1 | Zlib OR Apache-2.0 OR MIT |
| [byteorder](https://docs.rs/crate/byteorder/1.5.1/source/) | 1.5.1 | Unlicense OR MIT |
| [byteorder-lite](https://docs.rs/crate/byteorder-lite/0.1.0/source/) | 0.1.0 | Unlicense OR MIT |
| [bytes](https://docs.rs/crate/bytes/1.12.2/source/) | 1.12.2 | MIT |
| [cc](https://docs.rs/crate/cc/1.15.0/source/) | 1.15.0 | MIT OR Apache-2.0 |
| [cfg-if](https://docs.rs/crate/cfg-if/1.0.5/source/) | 1.0.5 | MIT OR Apache-2.0 |
| [color_quant](https://docs.rs/crate/color_quant/1.1.0/source/) | 1.1.0 | MIT |
| [concurrent-queue](https://docs.rs/crate/concurrent-queue/2.5.0/source/) | 2.5.0 | Apache-2.0 OR MIT |
| [convert_case](https://docs.rs/crate/convert_case/0.10.0/source/) | 0.10.0 | MIT |
| [core_maths](https://docs.rs/crate/core_maths/0.1.1/source/) | 0.1.1 | MIT |
| [crc32fast](https://docs.rs/crate/crc32fast/1.5.6/source/) | 1.5.6 | MIT OR Apache-2.0 |
| [crossbeam-channel](https://docs.rs/crate/crossbeam-channel/0.5.17/source/) | 0.5.17 | MIT OR Apache-2.0 |
| [crossbeam-deque](https://docs.rs/crate/crossbeam-deque/0.8.8/source/) | 0.8.8 | MIT OR Apache-2.0 |
| [crossbeam-epoch](https://docs.rs/crate/crossbeam-epoch/0.9.21/source/) | 0.9.21 | MIT OR Apache-2.0 |
| [crossbeam-utils](https://docs.rs/crate/crossbeam-utils/0.8.23/source/) | 0.8.23 | MIT OR Apache-2.0 |
| [data-url](https://docs.rs/crate/data-url/0.3.2/source/) | 0.3.2 | MIT OR Apache-2.0 |
| [derive_more](https://docs.rs/crate/derive_more/2.1.1/source/) | 2.1.1 | MIT |
| [derive_more-impl](https://docs.rs/crate/derive_more-impl/2.1.1/source/) | 2.1.1 | MIT |
| [displaydoc](https://docs.rs/crate/displaydoc/0.2.7/source/) | 0.2.7 | MIT OR Apache-2.0 |
| [dpi](https://docs.rs/crate/dpi/0.1.2/source/) | 0.1.2 | Apache-2.0 AND MIT |
| [dunce](https://docs.rs/crate/dunce/1.0.5/source/) | 1.0.5 | CC0-1.0 OR MIT-0 OR Apache-2.0 |
| [dyn-clone](https://docs.rs/crate/dyn-clone/1.0.20/source/) | 1.0.20 | MIT OR Apache-2.0 |
| [either](https://docs.rs/crate/either/1.19.0/source/) | 1.19.0 | MIT OR Apache-2.0 |
| [embed-resource](https://docs.rs/crate/embed-resource/3.0.12/source/) | 3.0.12 | MIT |
| [enumn](https://docs.rs/crate/enumn/0.1.14/source/) | 0.1.14 | MIT OR Apache-2.0 |
| [equator](https://docs.rs/crate/equator/0.4.2/source/) | 0.4.2 | MIT |
| [equator-macro](https://docs.rs/crate/equator-macro/0.4.2/source/) | 0.4.2 | MIT |
| [equivalent](https://docs.rs/crate/equivalent/1.0.3/source/) | 1.0.3 | Apache-2.0 OR MIT |
| [etagere](https://docs.rs/crate/etagere/0.2.15/source/) | 0.2.15 | MIT/Apache-2.0 |
| [euclid](https://docs.rs/crate/euclid/0.22.14/source/) | 0.22.14 | MIT OR Apache-2.0 |
| [event-listener](https://docs.rs/crate/event-listener/5.4.2/source/) | 5.4.2 | Apache-2.0 OR MIT |
| [event-listener-strategy](https://docs.rs/crate/event-listener-strategy/0.5.4/source/) | 0.5.4 | Apache-2.0 OR MIT |
| [exr](https://docs.rs/crate/exr/1.74.3/source/) | 1.74.3 | BSD-3-Clause |
| [fastrand](https://docs.rs/crate/fastrand/2.5.0/source/) | 2.5.0 | Apache-2.0 OR MIT |
| [fax](https://docs.rs/crate/fax/0.2.7/source/) | 0.2.7 | MIT |
| [fdeflate](https://docs.rs/crate/fdeflate/0.3.7/source/) | 0.3.7 | MIT OR Apache-2.0 |
| [find-msvc-tools](https://docs.rs/crate/find-msvc-tools/0.1.18/source/) | 0.1.18 | MIT OR Apache-2.0 |
| [flate2](https://docs.rs/crate/flate2/1.1.11/source/) | 1.1.11 | MIT OR Apache-2.0 |
| [float-cmp](https://docs.rs/crate/float-cmp/0.9.0/source/) | 0.9.0 | MIT |
| [flume](https://docs.rs/crate/flume/0.12.0/source/) | 0.12.0 | Apache-2.0/MIT |
| [foldhash](https://docs.rs/crate/foldhash/0.2.0/source/) | 0.2.0 | Zlib |
| [font-types](https://docs.rs/crate/font-types/0.12.7/source/) | 0.12.7 | MIT OR Apache-2.0 |
| [fontdb](https://docs.rs/crate/fontdb/0.24.0/source/) | 0.24.0 | MIT |
| [form_urlencoded](https://docs.rs/crate/form_urlencoded/1.2.3/source/) | 1.2.3 | MIT OR Apache-2.0 |
| [futures](https://docs.rs/crate/futures/0.3.34/source/) | 0.3.34 | MIT OR Apache-2.0 |
| [futures-channel](https://docs.rs/crate/futures-channel/0.3.34/source/) | 0.3.34 | MIT OR Apache-2.0 |
| [futures-core](https://docs.rs/crate/futures-core/0.3.34/source/) | 0.3.34 | MIT OR Apache-2.0 |
| [futures-executor](https://docs.rs/crate/futures-executor/0.3.34/source/) | 0.3.34 | MIT OR Apache-2.0 |
| [futures-io](https://docs.rs/crate/futures-io/0.3.34/source/) | 0.3.34 | MIT OR Apache-2.0 |
| [futures-macro](https://docs.rs/crate/futures-macro/0.3.34/source/) | 0.3.34 | MIT OR Apache-2.0 |
| [futures-sink](https://docs.rs/crate/futures-sink/0.3.34/source/) | 0.3.34 | MIT OR Apache-2.0 |
| [futures-task](https://docs.rs/crate/futures-task/0.3.34/source/) | 0.3.34 | MIT OR Apache-2.0 |
| [futures-util](https://docs.rs/crate/futures-util/0.3.34/source/) | 0.3.34 | MIT OR Apache-2.0 |
| [getrandom](https://docs.rs/crate/getrandom/0.3.4/source/) | 0.3.4 | MIT OR Apache-2.0 |
| [getrandom](https://docs.rs/crate/getrandom/0.4.4/source/) | 0.4.4 | MIT OR Apache-2.0 |
| [gif](https://docs.rs/crate/gif/0.14.2/source/) | 0.14.2 | MIT OR Apache-2.0 |
| [gpui](https://docs.rs/crate/gpui/0.3.0/source/) | 0.3.0 | Apache-2.0 |
| [gpui-macros](https://docs.rs/crate/gpui-macros/0.3.0/source/) | 0.3.0 | Apache-2.0 |
| [gpui_derive_refineable](https://docs.rs/crate/gpui_derive_refineable/0.3.0/source/) | 0.3.0 | Apache-2.0 |
| [gpui_http_client](https://docs.rs/crate/gpui_http_client/0.3.0/source/) | 0.3.0 | Apache-2.0 |
| [gpui_platform](https://docs.rs/crate/gpui_platform/0.3.0/source/) | 0.3.0 | Apache-2.0 |
| [gpui_platform_windows](https://docs.rs/crate/gpui_platform_windows/0.3.0/source/) | 0.3.0 | Apache-2.0 |
| [gpui_refineable](https://docs.rs/crate/gpui_refineable/0.3.0/source/) | 0.3.0 | Apache-2.0 |
| [gpui_renderer_d3d11](https://docs.rs/crate/gpui_renderer_d3d11/0.3.0/source/) | 0.3.0 | Apache-2.0 |
| [gpui_scheduler](https://docs.rs/crate/gpui_scheduler/0.3.0/source/) | 0.3.0 | Apache-2.0 |
| [gpui_shared_string](https://docs.rs/crate/gpui_shared_string/0.3.0/source/) | 0.3.0 | Apache-2.0 |
| [gpui_sum_tree](https://docs.rs/crate/gpui_sum_tree/0.3.0/source/) | 0.3.0 | Apache-2.0 |
| [gpui_util](https://docs.rs/crate/gpui_util/0.3.0/source/) | 0.3.0 | Apache-2.0 |
| [half](https://docs.rs/crate/half/2.7.1/source/) | 2.7.1 | MIT OR Apache-2.0 |
| [harfrust](https://docs.rs/crate/harfrust/0.12.0/source/) | 0.12.0 | MIT |
| [hash32](https://docs.rs/crate/hash32/0.3.1/source/) | 0.3.1 | MIT OR Apache-2.0 |
| [hashbrown](https://docs.rs/crate/hashbrown/0.16.1/source/) | 0.16.1 | MIT OR Apache-2.0 |
| [hashbrown](https://docs.rs/crate/hashbrown/0.17.2/source/) | 0.17.2 | MIT OR Apache-2.0 |
| [heapless](https://docs.rs/crate/heapless/0.9.4/source/) | 0.9.4 | MIT OR Apache-2.0 |
| [heck](https://docs.rs/crate/heck/0.5.0/source/) | 0.5.0 | MIT OR Apache-2.0 |
| [http](https://docs.rs/crate/http/1.6.0/source/) | 1.6.0 | MIT OR Apache-2.0 |
| [http-body](https://docs.rs/crate/http-body/1.1.0/source/) | 1.1.0 | MIT |
| [icu_collections](https://docs.rs/crate/icu_collections/2.4.0/source/) | 2.4.0 | Unicode-3.0 |
| [icu_locale_core](https://docs.rs/crate/icu_locale_core/2.4.0/source/) | 2.4.0 | Unicode-3.0 |
| [icu_locale_fallback](https://docs.rs/crate/icu_locale_fallback/2.4.0/source/) | 2.4.0 | Unicode-3.0 |
| [icu_locale_fallback_data](https://docs.rs/crate/icu_locale_fallback_data/2.4.0/source/) | 2.4.0 | Unicode-3.0 |
| [icu_normalizer](https://docs.rs/crate/icu_normalizer/2.4.0/source/) | 2.4.0 | Unicode-3.0 |
| [icu_normalizer_data](https://docs.rs/crate/icu_normalizer_data/2.4.0/source/) | 2.4.0 | Unicode-3.0 |
| [icu_properties](https://docs.rs/crate/icu_properties/2.4.0/source/) | 2.4.0 | Unicode-3.0 |
| [icu_properties_data](https://docs.rs/crate/icu_properties_data/2.4.0/source/) | 2.4.0 | Unicode-3.0 |
| [icu_provider](https://docs.rs/crate/icu_provider/2.4.0/source/) | 2.4.0 | Unicode-3.0 |
| [icu_segmenter](https://docs.rs/crate/icu_segmenter/2.4.0/source/) | 2.4.0 | Unicode-3.0 |
| [icu_segmenter_data](https://docs.rs/crate/icu_segmenter_data/2.4.0/source/) | 2.4.0 | Unicode-3.0 |
| [idna](https://docs.rs/crate/idna/1.1.0/source/) | 1.1.0 | MIT OR Apache-2.0 |
| [idna_adapter](https://docs.rs/crate/idna_adapter/1.2.2/source/) | 1.2.2 | Apache-2.0 OR MIT |
| [image](https://docs.rs/crate/image/0.25.10/source/) | 0.25.10 | MIT OR Apache-2.0 |
| [image-webp](https://docs.rs/crate/image-webp/0.2.5/source/) | 0.2.5 | MIT OR Apache-2.0 |
| [imagesize](https://docs.rs/crate/imagesize/0.15.0/source/) | 0.15.0 | MIT |
| [imgref](https://docs.rs/crate/imgref/1.12.3/source/) | 1.12.3 | CC0-1.0 OR Apache-2.0 |
| [indexmap](https://docs.rs/crate/indexmap/2.15.0/source/) | 2.15.0 | Apache-2.0 OR MIT |
| [inventory](https://docs.rs/crate/inventory/0.3.27/source/) | 0.3.27 | MIT OR Apache-2.0 |
| [itertools](https://docs.rs/crate/itertools/0.14.0/source/) | 0.14.0 | MIT OR Apache-2.0 |
| [itoa](https://docs.rs/crate/itoa/1.0.19/source/) | 1.0.19 | MIT OR Apache-2.0 |
| [jiff](https://docs.rs/crate/jiff/0.2.46/source/) | 0.2.46 | Unlicense OR MIT |
| [jiff-core](https://docs.rs/crate/jiff-core/0.1.8/source/) | 0.1.8 | Unlicense OR MIT |
| [jiff-static](https://docs.rs/crate/jiff-static/0.2.46/source/) | 0.2.46 | Unlicense OR MIT |
| [jiff-tzdb](https://docs.rs/crate/jiff-tzdb/0.1.10/source/) | 0.1.10 | Unlicense OR MIT |
| [jiff-tzdb-platform](https://docs.rs/crate/jiff-tzdb-platform/0.1.3/source/) | 0.1.3 | Unlicense OR MIT |
| [jobserver](https://docs.rs/crate/jobserver/0.1.36/source/) | 0.1.36 | MIT OR Apache-2.0 |
| [keyboard-types](https://docs.rs/crate/keyboard-types/0.8.3/source/) | 0.8.3 | MIT OR Apache-2.0 |
| [kurbo](https://docs.rs/crate/kurbo/0.13.2/source/) | 0.13.2 | Apache-2.0 OR MIT |
| [lebe](https://docs.rs/crate/lebe/0.5.3/source/) | 0.5.3 | BSD-3-Clause |
| [libc](https://docs.rs/crate/libc/0.2.192/source/) | 0.2.192 | MIT OR Apache-2.0 |
| [libm](https://docs.rs/crate/libm/0.2.16/source/) | 0.2.16 | MIT |
| [litemap](https://docs.rs/crate/litemap/0.8.3/source/) | 0.8.3 | Unicode-3.0 |
| [lock_api](https://docs.rs/crate/lock_api/0.4.14/source/) | 0.4.14 | MIT OR Apache-2.0 |
| [log](https://docs.rs/crate/log/0.4.35/source/) | 0.4.35 | MIT OR Apache-2.0 |
| [loop9](https://docs.rs/crate/loop9/0.1.5/source/) | 0.1.5 | MIT |
| [lyon_geom](https://docs.rs/crate/lyon_geom/1.0.20/source/) | 1.0.20 | MIT OR Apache-2.0 |
| [lyon_path](https://docs.rs/crate/lyon_path/1.0.19/source/) | 1.0.19 | MIT OR Apache-2.0 |
| [lzma-rust2](https://docs.rs/crate/lzma-rust2/0.27.0/source/) | 0.27.0 | Apache-2.0 |
| [maybe-rayon](https://docs.rs/crate/maybe-rayon/0.1.1/source/) | 0.1.1 | MIT |
| [memchr](https://docs.rs/crate/memchr/2.8.4/source/) | 2.8.4 | Unlicense OR MIT |
| [memmap2](https://docs.rs/crate/memmap2/0.9.12/source/) | 0.9.12 | MIT OR Apache-2.0 |
| [miniz_oxide](https://docs.rs/crate/miniz_oxide/0.8.9/source/) | 0.8.9 | MIT OR Zlib OR Apache-2.0 |
| [miniz_oxide](https://docs.rs/crate/miniz_oxide/0.9.1/source/) | 0.9.1 | MIT OR Zlib OR Apache-2.0 |
| [mio](https://docs.rs/crate/mio/1.2.5/source/) | 1.2.5 | MIT |
| [moxcms](https://docs.rs/crate/moxcms/0.8.2/source/) | 0.8.2 | BSD-3-Clause OR Apache-2.0 |
| [muda](https://docs.rs/crate/muda/0.22.3/source/) | 0.22.3 | Apache-2.0 OR MIT |
| [multiversion](https://docs.rs/crate/multiversion/0.8.1/source/) | 0.8.1 | MIT OR Apache-2.0 |
| [multiversion-macros](https://docs.rs/crate/multiversion-macros/0.8.1/source/) | 0.8.1 | MIT OR Apache-2.0 |
| [new_debug_unreachable](https://docs.rs/crate/new_debug_unreachable/1.0.6/source/) | 1.0.6 | MIT |
| [no_std_io2](https://docs.rs/crate/no_std_io2/0.9.4/source/) | 0.9.4 | Apache-2.0 OR MIT |
| [nom](https://docs.rs/crate/nom/8.0.0/source/) | 8.0.0 | MIT |
| [noop_proc_macro](https://docs.rs/crate/noop_proc_macro/0.3.0/source/) | 0.3.0 | MIT |
| [ntapi](https://docs.rs/crate/ntapi/0.4.3/source/) | 0.4.3 | Apache-2.0 OR MIT |
| [num-bigint](https://docs.rs/crate/num-bigint/0.4.8/source/) | 0.4.8 | MIT OR Apache-2.0 |
| [num-derive](https://docs.rs/crate/num-derive/0.4.2/source/) | 0.4.2 | MIT OR Apache-2.0 |
| [num-integer](https://docs.rs/crate/num-integer/0.1.47/source/) | 0.1.47 | MIT OR Apache-2.0 |
| [num-rational](https://docs.rs/crate/num-rational/0.4.2/source/) | 0.4.2 | MIT OR Apache-2.0 |
| [num-traits](https://docs.rs/crate/num-traits/0.2.19/source/) | 0.2.19 | MIT OR Apache-2.0 |
| [num_cpus](https://docs.rs/crate/num_cpus/1.17.0/source/) | 1.17.0 | MIT OR Apache-2.0 |
| [once_cell](https://docs.rs/crate/once_cell/1.21.4/source/) | 1.21.4 | MIT OR Apache-2.0 |
| [parking](https://docs.rs/crate/parking/2.2.1/source/) | 2.2.1 | Apache-2.0 OR MIT |
| [parking_lot](https://docs.rs/crate/parking_lot/0.12.5/source/) | 0.12.5 | MIT OR Apache-2.0 |
| [parking_lot_core](https://docs.rs/crate/parking_lot_core/0.9.12/source/) | 0.9.12 | MIT OR Apache-2.0 |
| [paste](https://docs.rs/crate/paste/1.0.15/source/) | 1.0.15 | MIT OR Apache-2.0 |
| [pastey](https://docs.rs/crate/pastey/0.1.1/source/) | 0.1.1 | MIT OR Apache-2.0 |
| [percent-encoding](https://docs.rs/crate/percent-encoding/2.3.2/source/) | 2.3.2 | MIT OR Apache-2.0 |
| [pico-args](https://docs.rs/crate/pico-args/0.5.0/source/) | 0.5.0 | MIT |
| [pin-project](https://docs.rs/crate/pin-project/1.2.0/source/) | 1.2.0 | Apache-2.0 OR MIT |
| [pin-project-internal](https://docs.rs/crate/pin-project-internal/1.2.0/source/) | 1.2.0 | Apache-2.0 OR MIT |
| [pin-project-lite](https://docs.rs/crate/pin-project-lite/0.2.19/source/) | 0.2.19 | Apache-2.0 OR MIT |
| [png](https://docs.rs/crate/png/0.18.1/source/) | 0.18.1 | MIT OR Apache-2.0 |
| [pollster](https://docs.rs/crate/pollster/0.4.0/source/) | 0.4.0 | Apache-2.0/MIT |
| [polycool](https://docs.rs/crate/polycool/0.4.0/source/) | 0.4.0 | MIT OR Apache-2.0 |
| [potential_utf](https://docs.rs/crate/potential_utf/0.1.6/source/) | 0.1.6 | Unicode-3.0 |
| [ppv-lite86](https://docs.rs/crate/ppv-lite86/0.2.21/source/) | 0.2.21 | MIT OR Apache-2.0 |
| [proc-macro2](https://docs.rs/crate/proc-macro2/1.0.107/source/) | 1.0.107 | MIT OR Apache-2.0 |
| [profiling](https://docs.rs/crate/profiling/1.0.18/source/) | 1.0.18 | MIT OR Apache-2.0 |
| [profiling-procmacros](https://docs.rs/crate/profiling-procmacros/1.0.18/source/) | 1.0.18 | MIT OR Apache-2.0 |
| [pxfm](https://docs.rs/crate/pxfm/0.2.2/source/) | 0.2.2 | BSD-3-Clause OR Apache-2.0 |
| [qoi](https://docs.rs/crate/qoi/0.4.1/source/) | 0.4.1 | MIT/Apache-2.0 |
| [quick-error](https://docs.rs/crate/quick-error/2.0.1/source/) | 2.0.1 | MIT/Apache-2.0 |
| [quote](https://docs.rs/crate/quote/1.0.47/source/) | 1.0.47 | MIT OR Apache-2.0 |
| [rand](https://docs.rs/crate/rand/0.9.5/source/) | 0.9.5 | MIT OR Apache-2.0 |
| [rand_chacha](https://docs.rs/crate/rand_chacha/0.9.0/source/) | 0.9.0 | MIT OR Apache-2.0 |
| [rand_core](https://docs.rs/crate/rand_core/0.9.5/source/) | 0.9.5 | MIT OR Apache-2.0 |
| [rav1e](https://docs.rs/crate/rav1e/0.8.1/source/) | 0.8.1 | BSD-2-Clause |
| [ravif](https://docs.rs/crate/ravif/0.13.0/source/) | 0.13.0 | BSD-3-Clause |
| [raw-window-handle](https://docs.rs/crate/raw-window-handle/0.6.2/source/) | 0.6.2 | MIT OR Apache-2.0 OR Zlib |
| [rayon](https://docs.rs/crate/rayon/1.12.0/source/) | 1.12.0 | MIT OR Apache-2.0 |
| [rayon-core](https://docs.rs/crate/rayon-core/1.13.0/source/) | 1.13.0 | MIT OR Apache-2.0 |
| [read-fonts](https://docs.rs/crate/read-fonts/0.41.0/source/) | 0.41.0 | MIT OR Apache-2.0 |
| [ref-cast](https://docs.rs/crate/ref-cast/1.0.27/source/) | 1.0.27 | MIT OR Apache-2.0 |
| [ref-cast-impl](https://docs.rs/crate/ref-cast-impl/1.0.27/source/) | 1.0.27 | MIT OR Apache-2.0 |
| [regex](https://docs.rs/crate/regex/1.13.2/source/) | 1.13.2 | MIT OR Apache-2.0 |
| [regex-automata](https://docs.rs/crate/regex-automata/0.4.19/source/) | 0.4.19 | MIT OR Apache-2.0 |
| [regex-syntax](https://docs.rs/crate/regex-syntax/0.8.12/source/) | 0.8.12 | MIT OR Apache-2.0 |
| [resvg](https://docs.rs/crate/resvg/0.49.0/source/) | 0.49.0 | Apache-2.0 OR MIT |
| [rfd](https://docs.rs/crate/rfd/0.18.0/source/) | 0.18.0 | MIT |
| [rgb](https://docs.rs/crate/rgb/0.8.53/source/) | 0.8.53 | MIT |
| [roxmltree](https://docs.rs/crate/roxmltree/0.21.3/source/) | 0.21.3 | MIT OR Apache-2.0 |
| [rustc-demangle](https://docs.rs/crate/rustc-demangle/0.1.28/source/) | 0.1.28 | MIT/Apache-2.0 |
| [rustc-hash](https://docs.rs/crate/rustc-hash/2.1.5/source/) | 2.1.5 | Apache-2.0 OR MIT |
| [rustc_version](https://docs.rs/crate/rustc_version/0.4.1/source/) | 0.4.1 | MIT OR Apache-2.0 |
| [rustversion](https://docs.rs/crate/rustversion/1.0.23/source/) | 1.0.23 | MIT OR Apache-2.0 |
| [ryu](https://docs.rs/crate/ryu/1.0.23/source/) | 1.0.23 | Apache-2.0 OR BSL-1.0 |
| [schemars](https://docs.rs/crate/schemars/1.2.3/source/) | 1.2.3 | MIT |
| [schemars_derive](https://docs.rs/crate/schemars_derive/1.2.3/source/) | 1.2.3 | MIT |
| [scopeguard](https://docs.rs/crate/scopeguard/1.2.0/source/) | 1.2.0 | MIT OR Apache-2.0 |
| [seahash](https://docs.rs/crate/seahash/4.1.0/source/) | 4.1.0 | MIT |
| [semver](https://docs.rs/crate/semver/1.0.28/source/) | 1.0.28 | MIT OR Apache-2.0 |
| [serde](https://docs.rs/crate/serde/1.0.230/source/) | 1.0.230 | MIT OR Apache-2.0 |
| [serde_core](https://docs.rs/crate/serde_core/1.0.230/source/) | 1.0.230 | MIT OR Apache-2.0 |
| [serde_derive](https://docs.rs/crate/serde_derive/1.0.230/source/) | 1.0.230 | MIT OR Apache-2.0 |
| [serde_derive_internals](https://docs.rs/crate/serde_derive_internals/0.30.0/source/) | 0.30.0 | MIT OR Apache-2.0 |
| [serde_json](https://docs.rs/crate/serde_json/1.0.157/source/) | 1.0.157 | MIT OR Apache-2.0 |
| [serde_spanned](https://docs.rs/crate/serde_spanned/1.1.3/source/) | 1.1.3 | MIT OR Apache-2.0 |
| [serde_urlencoded](https://docs.rs/crate/serde_urlencoded/0.7.1/source/) | 0.7.1 | MIT/Apache-2.0 |
| [sevenz-rust2](https://docs.rs/crate/sevenz-rust2/0.30.0/source/) | 0.30.0 | Apache-2.0 |
| [sha1_smol](https://docs.rs/crate/sha1_smol/1.0.1/source/) | 1.0.1 | BSD-3-Clause |
| [shlex](https://docs.rs/crate/shlex/2.0.1/source/) | 2.0.1 | MIT OR Apache-2.0 |
| [simd-adler32](https://docs.rs/crate/simd-adler32/0.3.10/source/) | 0.3.10 | MIT |
| [simd_helpers](https://docs.rs/crate/simd_helpers/0.1.1/source/) | 0.1.1 | MIT |
| [simplecss](https://docs.rs/crate/simplecss/0.2.2/source/) | 0.2.2 | Apache-2.0 OR MIT |
| [siphasher](https://docs.rs/crate/siphasher/1.0.5/source/) | 1.0.5 | MIT OR Apache-2.0 |
| [skrifa](https://docs.rs/crate/skrifa/0.44.0/source/) | 0.44.0 | MIT OR Apache-2.0 |
| [slab](https://docs.rs/crate/slab/0.4.12/source/) | 0.4.12 | MIT |
| [slotmap](https://docs.rs/crate/slotmap/1.1.1/source/) | 1.1.1 | Zlib |
| [smallvec](https://docs.rs/crate/smallvec/1.16.7/source/) | 1.16.7 | MIT OR Apache-2.0 |
| [smol_str](https://docs.rs/crate/smol_str/0.3.7/source/) | 0.3.7 | MIT OR Apache-2.0 |
| [socket2](https://docs.rs/crate/socket2/0.6.5/source/) | 0.6.5 | MIT OR Apache-2.0 |
| [spin](https://docs.rs/crate/spin/0.9.9/source/) | 0.9.9 | MIT |
| [spin](https://docs.rs/crate/spin/0.10.1/source/) | 0.10.1 | MIT |
| [stable_deref_trait](https://docs.rs/crate/stable_deref_trait/1.2.1/source/) | 1.2.1 | MIT OR Apache-2.0 |
| [static_assertions](https://docs.rs/crate/static_assertions/1.1.0/source/) | 1.1.0 | MIT OR Apache-2.0 |
| [strict-num](https://docs.rs/crate/strict-num/0.1.1/source/) | 0.1.1 | MIT |
| [strum](https://docs.rs/crate/strum/0.28.0/source/) | 0.28.0 | MIT |
| [strum_macros](https://docs.rs/crate/strum_macros/0.28.0/source/) | 0.28.0 | MIT |
| [svg_fmt](https://docs.rs/crate/svg_fmt/0.4.5/source/) | 0.4.5 | MIT/Apache-2.0 |
| [svgtypes](https://docs.rs/crate/svgtypes/0.16.2/source/) | 0.16.2 | Apache-2.0 OR MIT |
| [syn](https://docs.rs/crate/syn/2.0.119/source/) | 2.0.119 | MIT OR Apache-2.0 |
| [syn](https://docs.rs/crate/syn/3.0.10/source/) | 3.0.10 | MIT OR Apache-2.0 |
| [synstructure](https://docs.rs/crate/synstructure/0.14.0/source/) | 0.14.0 | MIT |
| [sysinfo](https://docs.rs/crate/sysinfo/0.31.4/source/) | 0.31.4 | MIT |
| [taffy](https://docs.rs/crate/taffy/0.16.1/source/) | 0.16.1 | MIT |
| [target-features](https://docs.rs/crate/target-features/0.1.6/source/) | 0.1.6 | MIT OR Apache-2.0 |
| [tempfile](https://docs.rs/crate/tempfile/3.27.0/source/) | 3.27.0 | MIT OR Apache-2.0 |
| [thiserror](https://docs.rs/crate/thiserror/2.0.21/source/) | 2.0.21 | MIT OR Apache-2.0 |
| [thiserror-impl](https://docs.rs/crate/thiserror-impl/2.0.21/source/) | 2.0.21 | MIT OR Apache-2.0 |
| [tiff](https://docs.rs/crate/tiff/0.11.3/source/) | 0.11.3 | MIT |
| [tiny-skia](https://docs.rs/crate/tiny-skia/0.12.0/source/) | 0.12.0 | BSD-3-Clause |
| [tiny-skia-path](https://docs.rs/crate/tiny-skia-path/0.12.0/source/) | 0.12.0 | BSD-3-Clause |
| [tinystr](https://docs.rs/crate/tinystr/0.8.5/source/) | 0.8.5 | Unicode-3.0 |
| [tinyvec](https://docs.rs/crate/tinyvec/1.13.3/source/) | 1.13.3 | Zlib OR Apache-2.0 OR MIT |
| [tokio](https://docs.rs/crate/tokio/1.54.1/source/) | 1.54.1 | MIT |
| [tokio-macros](https://docs.rs/crate/tokio-macros/2.7.2/source/) | 2.7.2 | MIT |
| [toml](https://docs.rs/crate/toml/1.2.3+spec-1.1.0/source/) | 1.2.3+spec-1.1.0 | MIT OR Apache-2.0 |
| [toml_datetime](https://docs.rs/crate/toml_datetime/1.1.3+spec-1.1.0/source/) | 1.1.3+spec-1.1.0 | MIT OR Apache-2.0 |
| [toml_parser](https://docs.rs/crate/toml_parser/1.1.7+spec-1.1.0/source/) | 1.1.7+spec-1.1.0 | MIT OR Apache-2.0 |
| [toml_writer](https://docs.rs/crate/toml_writer/1.2.0+spec-1.1.0/source/) | 1.2.0+spec-1.1.0 | MIT OR Apache-2.0 |
| [tray-icon](https://docs.rs/crate/tray-icon/0.28.0/source/) | 0.28.0 | MIT OR Apache-2.0 |
| [ttf-parser](https://docs.rs/crate/ttf-parser/0.25.1/source/) | 0.25.1 | MIT OR Apache-2.0 |
| [typed-path](https://docs.rs/crate/typed-path/0.13.0/source/) | 0.13.0 | MIT OR Apache-2.0 |
| [unicode-bidi](https://docs.rs/crate/unicode-bidi/0.3.18/source/) | 0.3.18 | MIT OR Apache-2.0 |
| [unicode-ident](https://docs.rs/crate/unicode-ident/1.0.27/source/) | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 |
| [unicode-script](https://docs.rs/crate/unicode-script/0.5.9/source/) | 0.5.9 | MIT OR Apache-2.0 |
| [unicode-segmentation](https://docs.rs/crate/unicode-segmentation/1.14.0/source/) | 1.14.0 | MIT OR Apache-2.0 |
| [unicode-vo](https://docs.rs/crate/unicode-vo/0.1.0/source/) | 0.1.0 | MIT/Apache-2.0 |
| [url](https://docs.rs/crate/url/2.5.9/source/) | 2.5.9 | MIT OR Apache-2.0 |
| [usvg](https://docs.rs/crate/usvg/0.49.0/source/) | 0.49.0 | Apache-2.0 OR MIT |
| [utf8_iter](https://docs.rs/crate/utf8_iter/1.1.0/source/) | 1.1.0 | Apache-2.0 OR MIT |
| [utf_types](https://docs.rs/crate/utf_types/1.0.0/source/) | 1.0.0 | Apache-2.0 OR MIT |
| [uuid](https://docs.rs/crate/uuid/1.29.3/source/) | 1.29.3 | Apache-2.0 OR MIT |
| [v_frame](https://docs.rs/crate/v_frame/0.3.9/source/) | 0.3.9 | BSD-2-Clause |
| [version_check](https://docs.rs/crate/version_check/0.9.5/source/) | 0.9.5 | MIT/Apache-2.0 |
| [vswhom](https://docs.rs/crate/vswhom/0.1.0/source/) | 0.1.0 | MIT |
| [vswhom-sys](https://docs.rs/crate/vswhom-sys/0.1.3/source/) | 0.1.3 | MIT |
| [waker-fn](https://docs.rs/crate/waker-fn/1.2.0/source/) | 1.2.0 | Apache-2.0 OR MIT |
| [wasm-bindgen](https://docs.rs/crate/wasm-bindgen/0.2.130/source/) | 0.2.130 | MIT OR Apache-2.0 |
| [wasm-bindgen-macro](https://docs.rs/crate/wasm-bindgen-macro/0.2.130/source/) | 0.2.130 | MIT OR Apache-2.0 |
| [wasm-bindgen-macro-support](https://docs.rs/crate/wasm-bindgen-macro-support/0.2.130/source/) | 0.2.130 | MIT OR Apache-2.0 |
| [wasm-bindgen-shared](https://docs.rs/crate/wasm-bindgen-shared/0.2.130/source/) | 0.2.130 | MIT OR Apache-2.0 |
| [web-time](https://docs.rs/crate/web-time/1.1.0/source/) | 1.1.0 | MIT OR Apache-2.0 |
| [weezl](https://docs.rs/crate/weezl/0.1.12/source/) | 0.1.12 | MIT OR Apache-2.0 |
| [which](https://docs.rs/crate/which/8.0.7/source/) | 8.0.7 | MIT |
| [winapi](https://docs.rs/crate/winapi/0.3.9/source/) | 0.3.9 | MIT/Apache-2.0 |
| [windows](https://docs.rs/crate/windows/0.57.0/source/) | 0.57.0 | MIT OR Apache-2.0 |
| [windows](https://docs.rs/crate/windows/0.61.3/source/) | 0.61.3 | MIT OR Apache-2.0 |
| [windows](https://docs.rs/crate/windows/0.62.2/source/) | 0.62.2 | MIT OR Apache-2.0 |
| [windows-capture](https://docs.rs/crate/windows-capture/1.5.0/source/) | 1.5.0 | MIT |
| [windows-collections](https://docs.rs/crate/windows-collections/0.2.0/source/) | 0.2.0 | MIT OR Apache-2.0 |
| [windows-collections](https://docs.rs/crate/windows-collections/0.3.2/source/) | 0.3.2 | MIT OR Apache-2.0 |
| [windows-core](https://docs.rs/crate/windows-core/0.57.0/source/) | 0.57.0 | MIT OR Apache-2.0 |
| [windows-core](https://docs.rs/crate/windows-core/0.61.2/source/) | 0.61.2 | MIT OR Apache-2.0 |
| [windows-core](https://docs.rs/crate/windows-core/0.62.2/source/) | 0.62.2 | MIT OR Apache-2.0 |
| [windows-future](https://docs.rs/crate/windows-future/0.2.1/source/) | 0.2.1 | MIT OR Apache-2.0 |
| [windows-future](https://docs.rs/crate/windows-future/0.3.2/source/) | 0.3.2 | MIT OR Apache-2.0 |
| [windows-implement](https://docs.rs/crate/windows-implement/0.57.0/source/) | 0.57.0 | MIT OR Apache-2.0 |
| [windows-implement](https://docs.rs/crate/windows-implement/0.60.2/source/) | 0.60.2 | MIT OR Apache-2.0 |
| [windows-interface](https://docs.rs/crate/windows-interface/0.57.0/source/) | 0.57.0 | MIT OR Apache-2.0 |
| [windows-interface](https://docs.rs/crate/windows-interface/0.59.3/source/) | 0.59.3 | MIT OR Apache-2.0 |
| [windows-link](https://docs.rs/crate/windows-link/0.1.3/source/) | 0.1.3 | MIT OR Apache-2.0 |
| [windows-link](https://docs.rs/crate/windows-link/0.2.1/source/) | 0.2.1 | MIT OR Apache-2.0 |
| [windows-numerics](https://docs.rs/crate/windows-numerics/0.2.0/source/) | 0.2.0 | MIT OR Apache-2.0 |
| [windows-numerics](https://docs.rs/crate/windows-numerics/0.3.1/source/) | 0.3.1 | MIT OR Apache-2.0 |
| [windows-registry](https://docs.rs/crate/windows-registry/0.6.1/source/) | 0.6.1 | MIT OR Apache-2.0 |
| [windows-result](https://docs.rs/crate/windows-result/0.1.2/source/) | 0.1.2 | MIT OR Apache-2.0 |
| [windows-result](https://docs.rs/crate/windows-result/0.3.4/source/) | 0.3.4 | MIT OR Apache-2.0 |
| [windows-result](https://docs.rs/crate/windows-result/0.4.1/source/) | 0.4.1 | MIT OR Apache-2.0 |
| [windows-strings](https://docs.rs/crate/windows-strings/0.4.2/source/) | 0.4.2 | MIT OR Apache-2.0 |
| [windows-strings](https://docs.rs/crate/windows-strings/0.5.1/source/) | 0.5.1 | MIT OR Apache-2.0 |
| [windows-sys](https://docs.rs/crate/windows-sys/0.61.2/source/) | 0.61.2 | MIT OR Apache-2.0 |
| [windows-targets](https://docs.rs/crate/windows-targets/0.52.6/source/) | 0.52.6 | MIT OR Apache-2.0 |
| [windows-threading](https://docs.rs/crate/windows-threading/0.1.0/source/) | 0.1.0 | MIT OR Apache-2.0 |
| [windows-threading](https://docs.rs/crate/windows-threading/0.2.1/source/) | 0.2.1 | MIT OR Apache-2.0 |
| [windows_x86_64_msvc](https://docs.rs/crate/windows_x86_64_msvc/0.52.6/source/) | 0.52.6 | MIT OR Apache-2.0 |
| [winnow](https://docs.rs/crate/winnow/1.0.5/source/) | 1.0.5 | MIT |
| [winreg](https://docs.rs/crate/winreg/0.56.0/source/) | 0.56.0 | MIT |
| [writeable](https://docs.rs/crate/writeable/0.6.4/source/) | 0.6.4 | Unicode-3.0 |
| [xmlwriter](https://docs.rs/crate/xmlwriter/0.1.0/source/) | 0.1.0 | MIT |
| [y4m](https://docs.rs/crate/y4m/0.8.0/source/) | 0.8.0 | MIT |
| [yoke](https://docs.rs/crate/yoke/0.8.4/source/) | 0.8.4 | Unicode-3.0 |
| [yoke-derive](https://docs.rs/crate/yoke-derive/0.8.4/source/) | 0.8.4 | Unicode-3.0 |
| [zed-scap](https://docs.rs/crate/zed-scap/0.3.0/source/) | 0.3.0 | MIT |
| [zerocopy](https://docs.rs/crate/zerocopy/0.8.66/source/) | 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT |
| [zerocopy-derive](https://docs.rs/crate/zerocopy-derive/0.8.66/source/) | 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT |
| [zerofrom](https://docs.rs/crate/zerofrom/0.1.8/source/) | 0.1.8 | Unicode-3.0 |
| [zerofrom-derive](https://docs.rs/crate/zerofrom-derive/0.1.8/source/) | 0.1.8 | Unicode-3.0 |
| [zerotrie](https://docs.rs/crate/zerotrie/0.2.5/source/) | 0.2.5 | Unicode-3.0 |
| [zerovec](https://docs.rs/crate/zerovec/0.11.9/source/) | 0.11.9 | Unicode-3.0 |
| [zerovec-derive](https://docs.rs/crate/zerovec-derive/0.11.7/source/) | 0.11.7 | Unicode-3.0 |
| [zip](https://docs.rs/crate/zip/9.4.1/source/) | 9.4.1 | MIT |
| [zlib-rs](https://docs.rs/crate/zlib-rs/0.6.10/source/) | 0.6.10 | Zlib |
| [zmij](https://docs.rs/crate/zmij/1.0.23/source/) | 1.0.23 | MIT |
| [zune-core](https://docs.rs/crate/zune-core/0.5.5/source/) | 0.5.5 | MIT OR Apache-2.0 OR Zlib |
| [zune-inflate](https://docs.rs/crate/zune-inflate/0.2.55/source/) | 0.2.55 | MIT OR Apache-2.0 OR Zlib |
| [zune-jpeg](https://docs.rs/crate/zune-jpeg/0.5.17/source/) | 0.5.17 | MIT OR Apache-2.0 OR Zlib |
