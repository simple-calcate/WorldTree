use serde::Deserialize;
use serde_json::{Value, json};
use std::env;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::time::Duration;
use worldtree_core::{CardType, ConceptCard, GitClientOptions, LogicCard, RepoConfig};
use worldtree_tauri_lib::commands::{
    AppStateCore, ImportedMarkdownFile, claim_redlink_impl, delete_concept_card_impl,
    delete_logic_card_impl, diff_card_draft_impl, exchange_gitee_oauth_code_impl,
    export_corpus_dir_impl, export_jsonl_bundle_impl, gitee_oauth_authorize_url_impl,
    github_device_code_poll_impl, github_device_code_start_impl, import_corpus_dir_impl,
    import_markdown_files_impl, load_workspace_state_impl, refresh_contribution_statuses_impl,
    reset_to_seed_impl, revert_all_drafts_impl, revert_draft_impl, save_concept_card_impl,
    save_logic_card_impl, save_repo_config_impl, set_workspace_dir_impl, submit_pr_impl,
    sync_upstream_corpus_impl,
};

#[derive(Debug, Deserialize)]
struct IpcRequest {
    id: Value,
    cmd: String,
    #[serde(default)]
    args: Value,
}

fn parse_args<T: for<'de> Deserialize<'de>>(args: Value) -> Result<T, String> {
    serde_json::from_value(args).map_err(|e| format!("参数解析失败：{e}"))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DirArg {
    dir: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveConceptArgs {
    #[serde(default)]
    original_id: Option<String>,
    card: ConceptCard,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveLogicArgs {
    #[serde(default)]
    original_id: Option<String>,
    card: LogicCard,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IdArg {
    id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TermArg {
    term: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CardTypeIdArgs {
    card_type: CardType,
    id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SourceDirArg {
    source_dir: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FilesArg {
    files: Vec<ImportedMarkdownFile>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TargetDirArg {
    #[serde(default)]
    target_dir: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExportJsonlArgs {
    #[serde(default)]
    out_dir: Option<String>,
    #[serde(default)]
    write_to_disk: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConfigArg {
    config: RepoConfig,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OverwriteDirtyArg {
    #[serde(default)]
    overwrite_dirty: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClientIdArg {
    #[serde(default)]
    client_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DevicePollArgs {
    device_code: String,
    #[serde(default)]
    client_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GiteeAuthUrlArgs {
    redirect_uri: String,
    state_param: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GiteeExchangeArgs {
    code: String,
    redirect_uri: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubmitPrArgs {
    #[serde(default)]
    token_override: Option<String>,
}

fn serialize_result<T: serde::Serialize>(res: Result<T, String>) -> Result<Value, String> {
    match res {
        Ok(val) => serde_json::to_value(val).map_err(|e| format!("响应序列化失败：{e}")),
        Err(e) => Err(e),
    }
}

fn dispatch_request(
    rt: &tokio::runtime::Runtime,
    core: &AppStateCore,
    req: &IpcRequest,
    out: &mut impl Write,
) -> Result<Value, String> {
    let args = if req.args.is_null() {
        json!({})
    } else {
        req.args.clone()
    };

    match req.cmd.as_str() {
        "load_workspace_state" => serialize_result(load_workspace_state_impl(core)),
        "set_workspace_dir" => {
            let a: DirArg = parse_args(args)?;
            serialize_result(set_workspace_dir_impl(core, a.dir))
        }
        "save_concept_card" => {
            let a: SaveConceptArgs = parse_args(args)?;
            serialize_result(save_concept_card_impl(core, a.original_id, a.card))
        }
        "save_logic_card" => {
            let a: SaveLogicArgs = parse_args(args)?;
            serialize_result(save_logic_card_impl(core, a.original_id, a.card))
        }
        "delete_concept_card" => {
            let a: IdArg = parse_args(args)?;
            serialize_result(delete_concept_card_impl(core, a.id))
        }
        "delete_logic_card" => {
            let a: IdArg = parse_args(args)?;
            serialize_result(delete_logic_card_impl(core, a.id))
        }
        "claim_redlink" => {
            let a: TermArg = parse_args(args)?;
            serialize_result(claim_redlink_impl(core, a.term))
        }
        "diff_card_draft" => {
            let a: CardTypeIdArgs = parse_args(args)?;
            serialize_result(diff_card_draft_impl(core, a.card_type, a.id))
        }
        "revert_draft" => {
            let a: CardTypeIdArgs = parse_args(args)?;
            serialize_result(revert_draft_impl(core, a.card_type, a.id))
        }
        "revert_all_drafts" => serialize_result(revert_all_drafts_impl(core)),
        "reset_to_seed" => serialize_result(reset_to_seed_impl(core)),
        "import_corpus_dir" => {
            let a: SourceDirArg = parse_args(args)?;
            serialize_result(import_corpus_dir_impl(core, a.source_dir))
        }
        "import_markdown_files" => {
            let a: FilesArg = parse_args(args)?;
            serialize_result(import_markdown_files_impl(core, a.files))
        }
        "export_corpus_dir" => {
            let a: TargetDirArg = parse_args(args)?;
            serialize_result(export_corpus_dir_impl(core, a.target_dir))
        }
        "export_jsonl_bundle" => {
            let a: ExportJsonlArgs = parse_args(args)?;
            serialize_result(export_jsonl_bundle_impl(core, a.out_dir, a.write_to_disk))
        }
        "save_repo_config" => {
            let a: ConfigArg = parse_args(args)?;
            serialize_result(save_repo_config_impl(core, a.config))
        }
        "sync_upstream_corpus" => {
            let a: OverwriteDirtyArg = parse_args(args)?;
            serialize_result(rt.block_on(sync_upstream_corpus_impl(core, a.overwrite_dirty)))
        }
        "github_device_code_start" => {
            let a: ClientIdArg = parse_args(args)?;
            serialize_result(rt.block_on(github_device_code_start_impl(core, a.client_id)))
        }
        "github_device_code_poll" => {
            let a: DevicePollArgs = parse_args(args)?;
            serialize_result(rt.block_on(github_device_code_poll_impl(
                core,
                a.device_code,
                a.client_id,
            )))
        }
        "gitee_oauth_authorize_url" => {
            let a: GiteeAuthUrlArgs = parse_args(args)?;
            serialize_result(gitee_oauth_authorize_url_impl(
                core,
                a.redirect_uri,
                a.state_param,
            ))
        }
        "exchange_gitee_oauth_code" => {
            let a: GiteeExchangeArgs = parse_args(args)?;
            serialize_result(rt.block_on(exchange_gitee_oauth_code_impl(
                core,
                a.code,
                a.redirect_uri,
            )))
        }
        "submit_pr" => {
            let a: SubmitPrArgs = parse_args(args)?;
            serialize_result(rt.block_on(submit_pr_impl(core, a.token_override, |steps| {
                let evt = json!({
                    "type": "event",
                    "event": "submit-progress",
                    "payload": steps,
                });
                let _ = writeln!(out, "{evt}");
                let _ = out.flush();
            })))
        }
        "refresh_contribution_statuses" => {
            serialize_result(rt.block_on(refresh_contribution_statuses_impl(core)))
        }
        other => Err(format!("未知的 Tauri IPC 命令：{other}")),
    }
}

fn main() {
    let mut app_data_dir: Option<PathBuf> = None;
    let mut export_dir: Option<PathBuf> = None;

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--app-data-dir" => {
                app_data_dir = args.next().map(PathBuf::from);
            }
            "--export-dir" => {
                export_dir = args.next().map(PathBuf::from);
            }
            other => {
                eprintln!("Unknown argument: {other}");
                std::process::exit(2);
            }
        }
    }

    let app_data_dir = app_data_dir.unwrap_or_else(|| {
        env::temp_dir().join(format!("worldtree_tauri_ipc_{}", std::process::id()))
    });
    let export_dir = export_dir.unwrap_or_else(|| app_data_dir.join("exports"));

    let git_options = GitClientOptions {
        fork_poll_attempts: 4,
        fork_poll_interval: Duration::from_millis(20),
        request_timeout: Duration::from_secs(10),
    };

    let core = AppStateCore::open_with_options(app_data_dir, export_dir, git_options)
        .expect("failed to initialize AppStateCore");
    let rt = tokio::runtime::Runtime::new().expect("failed to create tokio runtime");

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());

    for line_res in stdin.lock().lines() {
        let line = match line_res {
            Ok(l) => l,
            Err(e) => {
                eprintln!("stdin read error: {e}");
                break;
            }
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: IpcRequest = match serde_json::from_str(trimmed) {
            Ok(r) => r,
            Err(e) => {
                let err_resp = json!({
                    "type": "response",
                    "id": null,
                    "ok": false,
                    "error": format!("IPC JSON 请求解析失败：{e}"),
                });
                let _ = writeln!(out, "{err_resp}");
                let _ = out.flush();
                continue;
            }
        };

        let resp = match dispatch_request(&rt, &core, &req, &mut out) {
            Ok(result) => json!({
                "type": "response",
                "id": req.id,
                "ok": true,
                "result": result,
            }),
            Err(error) => json!({
                "type": "response",
                "id": req.id,
                "ok": false,
                "error": error,
            }),
        };
        let _ = writeln!(out, "{resp}");
        let _ = out.flush();
    }
}
