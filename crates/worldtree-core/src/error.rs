use thiserror::Error;

#[derive(Debug, Error)]
pub enum WorldTreeError {
    #[error("解析失败：{0}")]
    Parse(String),

    #[error("文件读写失败：{0}")]
    Io(#[from] std::io::Error),

    #[error("序列化或反序列化失败：{0}")]
    SerdeJson(#[from] serde_json::Error),

    #[error("YAML 解析或序列化失败：{0}")]
    SerdeYaml(#[from] serde_norway::Error),

    #[error("校验未通过，无法继续操作：{0}")]
    ValidationBlocked(String),

    #[error("{0}")]
    GitHost(String),

    #[error("{0}")]
    InvalidConfig(String),
}

pub type Result<T> = std::result::Result<T, WorldTreeError>;
