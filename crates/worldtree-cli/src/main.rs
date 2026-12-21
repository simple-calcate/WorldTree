use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use serde::Serialize;
use std::path::PathBuf;
use std::process::ExitCode;
use worldtree_core::{
    DagReport, ExportStats, ValidationReport, ValidationSeverity, build_dag_report,
    build_export_datasets, load_corpus_from_dir, validate_corpus, write_export_bundle,
};

#[derive(Parser)]
#[command(
    name = "worldtree-cli",
    version,
    about = "WorldTree 概念依赖图谱校验与训练语料导出命令行工具"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// 校验本地语料库的结构、DAG 无环性与风格红线
    Validate {
        /// 语料库根目录（包含 concepts/ 或 seed-corpus/concepts/）
        #[arg(long, default_value = ".")]
        root: PathBuf,
        /// 输出 JSON 格式校验报告
        #[arg(long)]
        json: bool,
    },
    /// 校验并导出标准 messages 格式 JSONL 训练语料与统计文件
    Export {
        /// 语料库根目录（包含 concepts/ 或 seed-corpus/concepts/）
        #[arg(long, default_value = ".")]
        root: PathBuf,
        /// 导出目标目录
        #[arg(long)]
        out: PathBuf,
    },
    /// 统计语料库拓扑深度、红链池与样本规模
    Stats {
        /// 语料库根目录（包含 concepts/ 或 seed-corpus/concepts/）
        #[arg(long, default_value = ".")]
        root: PathBuf,
        /// 输出 JSON 格式统计摘要
        #[arg(long)]
        json: bool,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ValidateJsonOutput {
    ok: bool,
    dag: DagReport,
    validation: ValidationReport,
    stats: ExportStats,
}

fn load_and_analyze(
    root: &PathBuf,
) -> Result<(
    DagReport,
    ValidationReport,
    worldtree_core::ExportDatasetBundle,
)> {
    let (concepts, logic_cards) = load_corpus_from_dir(root)
        .with_context(|| format!("加载语料库失败：{}", root.display()))?;
    let dag = build_dag_report(&concepts, &logic_cards);
    let validation = validate_corpus(&concepts, &logic_cards, &dag);
    let bundle = build_export_datasets(&concepts, &logic_cards, &dag, &validation);
    Ok((dag, validation, bundle))
}

fn print_chinese_validation_summary(
    dag: &DagReport,
    validation: &ValidationReport,
    stats: &ExportStats,
) {
    println!(
        "概念卡片: {} | 逻辑推理卡片: {}",
        stats.total_concepts, stats.total_logic_cards
    );
    println!(
        "最大拓扑深度: L{} | 待定义红链: {}",
        dag.max_depth,
        dag.red_links.len()
    );
    println!(
        "校验结果: {} 个阻断错误, {} 条风格建议, {} 条提示",
        validation.error_count, validation.warning_count, validation.info_count
    );
    println!(
        "可导出训练样本: {} 条 (约 {} tokens)",
        stats.merged_samples, stats.estimated_tokens
    );

    if !dag.cycles.is_empty() {
        eprintln!("\n检测到循环定义闭环：");
        for cyc in &dag.cycles {
            eprintln!("  - {}", cyc.path_display);
        }
    }

    let errors: Vec<_> = validation
        .issues
        .iter()
        .filter(|i| i.severity == ValidationSeverity::Error)
        .collect();
    if !errors.is_empty() {
        eprintln!("\n阻断错误明细：");
        for err in errors {
            eprintln!("  - [{}] {}: {}", err.code, err.card_title, err.message);
        }
    }
}

fn run() -> Result<ExitCode> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Validate { root, json } => {
            let (dag, validation, bundle) = load_and_analyze(&root)?;
            let ok = validation.error_count == 0 && dag.cycles.is_empty();
            if json {
                let payload = ValidateJsonOutput {
                    ok,
                    dag,
                    validation,
                    stats: bundle.stats,
                };
                println!("{}", serde_json::to_string_pretty(&payload)?);
            } else {
                print_chinese_validation_summary(&dag, &validation, &bundle.stats);
            }
            Ok(if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            })
        }
        Commands::Export { root, out } => {
            let (dag, validation, bundle) = load_and_analyze(&root)?;
            if validation.error_count > 0 || !dag.cycles.is_empty() {
                print_chinese_validation_summary(&dag, &validation, &bundle.stats);
                eprintln!("\n导出已中止：请先修复以上闭环或阻断错误。");
                return Ok(ExitCode::from(1));
            }
            write_export_bundle(&bundle, &out)
                .with_context(|| format!("写入导出目录失败：{}", out.display()))?;
            println!("语料导出完成，输出目录：{}", out.display());
            println!(
                "  - concepts_qa.jsonl: {} 条",
                bundle.stats.qa_samples
            );
            println!(
                "  - recursive_dialogues.jsonl: {} 条",
                bundle.stats.dialogue_samples
            );
            println!(
                "  - logic_reasoning.jsonl: {} 条",
                bundle.stats.logic_samples
            );
            println!(
                "  - dataset_merged.jsonl: {} 条（约 {} tokens）",
                bundle.stats.merged_samples, bundle.stats.estimated_tokens
            );
            println!("  - export_stats.json");
            Ok(ExitCode::SUCCESS)
        }
        Commands::Stats { root, json } => {
            let (dag, _validation, bundle) = load_and_analyze(&root)?;
            let stats = &bundle.stats;
            if json {
                println!("{}", serde_json::to_string_pretty(stats)?);
            } else {
                println!(
                    "概念节点总数: {} (有效: {}, 锚点: {})",
                    stats.total_concepts, stats.valid_concepts, stats.anchor_count
                );
                println!("图谱节点总数: {} (含红链)", dag.nodes.len());
                println!(
                    "最大拓扑深度: L{} | 待定义红链: {}",
                    stats.max_depth, stats.red_link_count
                );
                println!(
                    "逻辑推理卡片: {} (有效: {}) | 总对话轮次: {}",
                    stats.total_logic_cards, stats.valid_logic_cards, stats.total_dialogue_turns
                );
                println!(
                    "样本统计: QA {} / 对话 {} / 逻辑 {} / 合并去重 {} (约 {} tokens)",
                    stats.qa_samples,
                    stats.dialogue_samples,
                    stats.logic_samples,
                    stats.merged_samples,
                    stats.estimated_tokens
                );
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(err) => {
            eprintln!("执行失败：{err:#}");
            ExitCode::from(1)
        }
    }
}
