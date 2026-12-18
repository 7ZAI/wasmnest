//! 应用常量定义
//!
//! **迁移**：机制常量真源在 `wasmnest-base` crate 的 `constants` 模块，
//! 本文件 `pub use ...::*` 保留模块路径与公开名字，宿主其余代码经
//! `crate::system::constants::*` 引用不受影响。
//!
//! **终端背景图三常量为宿主自持**：壁纸参数（文件名前缀 / 扩展名白名单 / 字节
//! 上限）已随 ABI v29 下沉为插件注册声明（传输面按声明伺服静态文件），lib 侧
//! 副本已删；宿主的选图 / 复制 / 校验命令面自持同值（值与插件声明必须一致，
//! 由契约测试的「真文件 ⇒ 200」闭环间接钉住）。

pub use wasmnest_base::constants::*;

/// 无应用运行时请求前端选择关闭方式（直接关闭 / 后台运行）— 桌面宿主自持事件
pub const WINDOW_CLOSE_CHOICE_REQUESTED: &str = "window-close-choice-requested";

/// 终端背景图片文件名前缀（复制后的文件统一命名为 `<前缀>.<ext>`）
pub const TERMINAL_BG_FILE_PREFIX: &str = "terminal_bg";

/// 支持的终端背景图片扩展名
pub const TERMINAL_BG_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "ico"];

/// 背景图片文件大小上限（20MB；与插件 fileServe 声明 maxBytes 同值）
pub const TERMINAL_BG_MAX_BYTES: u64 = 20 * 1024 * 1024;
