//! 独立文件转换服务与插件加载系统。

pub mod plugins;
pub mod service;

pub use plugins::{PluginManager, BUILTIN_ID};
pub use service::{available_formats, is_text_file, ConversionFormat, FileConversionService};
