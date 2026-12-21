use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GraphViewMode {
    #[default]
    Subtree,
    GlobalTopology,
    RedLinkPool,
}

impl GraphViewMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Subtree => "局部子树",
            Self::GlobalTopology => "全局拓扑",
            Self::RedLinkPool => "红链任务池",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LayoutDirection {
    #[default]
    LeftToRight,
    BottomToTop,
    TopToBottom,
}

impl LayoutDirection {
    pub fn label(self) -> &'static str {
        match self {
            Self::LeftToRight => "从左到右 (L0→Ln)",
            Self::BottomToTop => "自底向上 (L0→Ln)",
            Self::TopToBottom => "自顶向下 (L0→Ln)",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::LeftToRight => Self::BottomToTop,
            Self::BottomToTop => Self::TopToBottom,
            Self::TopToBottom => Self::LeftToRight,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeVariant {
    #[default]
    ArchivalPaperLight,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopConfig {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_dir: Option<PathBuf>,
    #[serde(default)]
    pub recent_workspaces: Vec<PathBuf>,
    #[serde(default)]
    pub graph_view_mode: GraphViewMode,
    #[serde(default)]
    pub layout_direction: LayoutDirection,
    #[serde(default = "default_subtree_hops")]
    pub subtree_hops: usize,
    #[serde(default = "default_left_sidebar_width")]
    pub left_sidebar_width: f32,
    #[serde(default = "default_right_inspector_width")]
    pub right_inspector_width: f32,
    #[serde(default)]
    pub theme_variant: ThemeVariant,
}

fn default_schema_version() -> u32 {
    1
}

fn default_subtree_hops() -> usize {
    2
}

fn default_left_sidebar_width() -> f32 {
    250.0
}

fn default_right_inspector_width() -> f32 {
    380.0
}

impl Default for DesktopConfig {
    fn default() -> Self {
        Self {
            schema_version: default_schema_version(),
            workspace_dir: None,
            recent_workspaces: Vec::new(),
            graph_view_mode: GraphViewMode::default(),
            layout_direction: LayoutDirection::default(),
            subtree_hops: default_subtree_hops(),
            left_sidebar_width: default_left_sidebar_width(),
            right_inspector_width: default_right_inspector_width(),
            theme_variant: ThemeVariant::default(),
        }
    }
}

impl DesktopConfig {
    pub fn load_or_default(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(path)
            .with_context(|| format!("读取桌面配置文件失败：{}", path.display()))?;
        let mut cfg: Self = serde_json::from_str(&raw)
            .with_context(|| format!("解析桌面配置文件失败（JSON 格式有误）：{}", path.display()))?;
        cfg.subtree_hops = cfg.subtree_hops.clamp(1, 8);
        if cfg.left_sidebar_width <= 120.0 {
            cfg.left_sidebar_width = default_left_sidebar_width();
        }
        if cfg.right_inspector_width <= 220.0 {
            cfg.right_inspector_width = default_right_inspector_width();
        }
        Ok(cfg)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)
                .with_context(|| format!("创建配置目录失败：{}", parent.display()))?;
        }
        let tmp_name = format!(
            "{}.tmp.{}",
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("config.json"),
            std::process::id()
        );
        let tmp_path = path.with_file_name(tmp_name);
        let json = serde_json::to_string_pretty(self).context("序列化桌面配置失败")?;
        fs::write(&tmp_path, json)
            .with_context(|| format!("写入临时配置文件失败：{}", tmp_path.display()))?;
        fs::rename(&tmp_path, path)
            .with_context(|| format!("保存配置文件失败：{}", path.display()))?;
        Ok(())
    }

    pub fn record_recent_workspace(&mut self, dir: &Path) {
        let canonical = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
        self.workspace_dir = Some(canonical.clone());
        self.recent_workspaces.retain(|existing| existing != &canonical);
        self.recent_workspaces.insert(0, canonical);
        self.recent_workspaces.truncate(10);
    }
}

pub fn resolve_config_path(explicit: Option<&Path>) -> PathBuf {
    if let Some(path) = explicit {
        return path.to_path_buf();
    }
    if let Ok(env_path) = env::var("WORLDTREE_DESKTOP_CONFIG")
        && !env_path.trim().is_empty()
    {
        return PathBuf::from(env_path.trim());
    }
    if let Ok(xdg_cfg) = env::var("XDG_CONFIG_HOME")
        && !xdg_cfg.trim().is_empty()
    {
        return PathBuf::from(xdg_cfg.trim())
            .join("worldtree-desktop")
            .join("config.json");
    }
    if let Some(home) = home_dir() {
        return home
            .join(".config")
            .join("worldtree-desktop")
            .join("config.json");
    }
    PathBuf::from(".worldtree-desktop-config.json")
}

pub fn default_workspace_dir() -> PathBuf {
    if let Ok(xdg_data) = env::var("XDG_DATA_HOME")
        && !xdg_data.trim().is_empty()
    {
        return PathBuf::from(xdg_data.trim())
            .join("worldtree-desktop")
            .join("workspace");
    }
    if let Some(home) = home_dir() {
        return home
            .join(".local")
            .join("share")
            .join("worldtree-desktop")
            .join("workspace");
    }
    PathBuf::from(".worldtree-desktop-workspace")
}

pub fn resolve_workspace_dir(explicit: Option<&Path>, config: &DesktopConfig) -> PathBuf {
    if let Some(path) = explicit {
        return path.to_path_buf();
    }
    if let Some(saved) = &config.workspace_dir {
        return saved.clone();
    }
    default_workspace_dir()
}

fn home_dir() -> Option<PathBuf> {
    env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
}
