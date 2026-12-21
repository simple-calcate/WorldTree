use clap::Parser;
use ely_gpui_component::theme::{Mode, Theme};
use gpui::{App, WindowBounds, WindowOptions, bounds, point, prelude::*, px, size};
use std::path::PathBuf;
use std::process::ExitCode;
use worldtree_desktop::controller::DesktopAppController;
use worldtree_desktop::graph_layout::verify_no_node_overlap;
use worldtree_desktop::theme::worldtree_light_palette;
use worldtree_desktop::ui::{WorldTreeWorkbench, bind_keys};

#[derive(Debug, Parser)]
#[command(
    name = "worldtree-desktop",
    version,
    about = "WorldTree 概念依赖图谱与逻辑推理语料库桌面端工作台 (GPUI)"
)]
struct Cli {
    /// 指定本地工作区目录（覆盖配置文件中的 workspace_dir）
    #[arg(long, value_name = "DIR")]
    workspace: Option<PathBuf>,

    /// 指定桌面配置文件路径
    #[arg(long, value_name = "FILE")]
    config: Option<PathBuf>,

    /// 执行无窗口启动与布局校验检查并退出
    #[arg(long)]
    check: bool,
}

fn main() -> ExitCode {
    let cli = Cli::parse();

    let controller = match DesktopAppController::open(
        cli.workspace.as_deref(),
        cli.config.as_deref(),
    ) {
        Ok(c) => c,
        Err(err) => {
            eprintln!("启动失败：{err}");
            return ExitCode::from(1);
        }
    };

    if cli.check {
        let overlap_ok = verify_no_node_overlap(&controller.graph_layout);
        let cycles = controller.store_dag.cycles.len();
        let errs = controller.store_validation.error_count;
        println!(
            "WorldTree Desktop 自检通过\n工作区: {}\n配置文件: {}\n概念卡片: {} | 逻辑卡片: {} | 最大深度: L{} | 待定红链: {}\n图谱布局节点: {} | 节点无重叠: {}\n闭环数量: {} | 阻断错误: {}",
            controller.store.root_dir().display(),
            controller.config_path.display(),
            controller.store.concepts().len(),
            controller.store.logic_cards().len(),
            controller.store_dag.max_depth,
            controller.store_dag.red_links.len(),
            controller.graph_layout.nodes.len(),
            if overlap_ok { "是" } else { "否" },
            cycles,
            errs
        );
        if !overlap_ok {
            eprintln!("错误：检测到 DAG 布局存在节点重叠。");
            return ExitCode::from(1);
        }
        return ExitCode::SUCCESS;
    }

    gpui_platform::application()
        .with_assets(ely_gpui_component::Assets)
        .run(move |cx: &mut App| {
            if let Err(err) = ely_gpui_component::init(cx) {
                eprintln!("初始化 Ely GPUI 组件库失败：{err:#}");
                cx.quit();
                return;
            }
            Theme::set_palette(Mode::Light, Some(worldtree_light_palette()), cx);
            Theme::set_mode_now(Mode::Light, cx);
            bind_keys(cx);

            let initial_bounds = BoundsOptions::default_bounds();
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(initial_bounds)),
                window_min_size: Some(size(px(1024.0), px(680.0))),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some("WorldTree · 概念依赖图谱工坊".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };

            let _ = cx.open_window(options, |window, cx| {
                let view = cx.new(|cx| WorldTreeWorkbench::new(controller, window, cx));
                let focus = view.read(cx).focus.clone();
                window.focus(&focus, cx);
                view
            });
            cx.activate(true);
        });

    ExitCode::SUCCESS
}

struct BoundsOptions;

impl BoundsOptions {
    fn default_bounds() -> gpui::Bounds<gpui::Pixels> {
        bounds(point(px(80.0), px(60.0)), size(px(1440.0), px(900.0)))
    }
}
