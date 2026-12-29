#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![recursion_limit = "512"]

use gpui_kit::App;
use std::path::PathBuf;

mod actions;
mod app_state;
mod assets;
mod core;
mod keybindings;
mod launch_args;
mod service;
mod settings;
mod theme;
mod ui;

rust_i18n::i18n!("locales", fallback = "en");

use crate::assets::Assets;
pub use crate::launch_args::{CliArgs, LaunchArgs};
use ui::workspace::Workspace;

fn main() {
    init_panic_hook();

    let launch_args = LaunchArgs::parse();

    if launch_args.show_help {
        println!("{}", launch_args::cli_help_text());
        return;
    }

    if launch_args.wants_headless_diff_export() {
        let settings = settings::Settings::load();
        match execute_headless_diff_html_export(&launch_args, &settings) {
            Ok((res, summary, open_after)) => {
                println!("{summary}");
                if open_after {
                    service::diff_service::open_file_in_browser(&res.output_path);
                }
                return;
            }
            Err(err) => {
                eprintln!("xvw: {err}");
                std::process::exit(1);
            }
        }
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("initialize tokio runtime");
    let _guard = rt.enter();

    let app = gpui_kit::application().with_assets(Assets);

    app.run(move |cx| {
        init_app(cx);
        Workspace::open_window(cx, launch_args).detach();
    });
}

fn execute_headless_diff_html_export(
    launch_args: &LaunchArgs,
    app_settings: &settings::Settings,
) -> Result<(service::diff_service::DiffHtmlExportResult, String, bool), String> {
    let plan = launch_args
        .resolve_headless_diff_export(app_settings)?
        .ok_or_else(|| "headless diff export was not requested".to_string())?;

    let open_after = plan.config.settings.open_after_export;
    let scope_cli = plan.config.settings.scope.cli_value();
    let layout_cli = plan.config.settings.layout.cli_value();
    let theme_cli = plan.config.settings.theme.cli_value().to_string();
    let interactive = plan.config.settings.has_any_interactive_script();

    let res = service::diff_service::export_diff_html_from_paths(&plan.left_path, &plan.right_path, &plan.output_path, plan.config)
        .map_err(|e| format!("failed to export diff HTML: {}", ui::i18n::errors::format_diff_service_error(&e)))?;

    let rows_str = crate::core::format::format_with_commas(res.summary.exported_rows);
    let bytes_written_usize = usize::try_from(res.bytes_written).unwrap_or(usize::MAX);
    let size_str = crate::core::format::format_size_friendly(bytes_written_usize);
    let chunks_str = crate::core::format::format_with_commas(res.summary.stats.diff_chunk_count);

    let mut summary = format!(
        "Exported diff HTML to {} ({size_str}, {rows_str} rows, {chunks_str} differing chunk(s); scope={scope_cli}, layout={layout_cli}, theme={theme_cli}, interactive={interactive})",
        res.output_path.display()
    );
    if res.summary.truncated {
        summary.push_str(&format!(
            "\nWarning: report truncated at row cap ({rows_str} / {} planned rows; {} differing chunk(s) omitted)",
            crate::core::format::format_with_commas(res.summary.planned_rows),
            crate::core::format::format_with_commas(res.summary.omitted_diff_chunks),
        ));
    }

    Ok((res, summary, open_after))
}

/// Sets up a global panic hook with backtrace logging to a safe application data path.
fn init_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("CRITICAL PANIC: {info}\n{:?}", std::backtrace::Backtrace::force_capture());
        eprintln!("{msg}");
        let log_path = dirs::data_local_dir()
            .or_else(dirs::config_dir)
            .map(|p| p.join("xvw"))
            .and_then(|dir| {
                std::fs::create_dir_all(&dir).ok()?;
                Some(dir.join("xvw_panic.log"))
            })
            .unwrap_or_else(|| PathBuf::from("xvw_panic.log"));
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(log_path) {
            use std::io::Write as _;
            let _ = writeln!(file, "{msg}\n----------------------------------------\n");
        }
    }));
}

/// Initializes application services, themes, keybindings, and UI subsystems.
fn init_app(cx: &mut App) {
    let settings = settings::Settings::load();

    ui::i18n::init(&settings);
    app_state::AppState::init_with_settings(cx, &settings);
    gpui_kit::init(cx);
    theme::init(cx);
    theme::apply_settings(&settings, None, cx);
    settings::register_quit_handler(cx);
    service::bookmark_service::register_quit_handler(cx);
    service::pattern_service::register_quit_handler(cx);
    service::yara_service::register_quit_handler(cx);
    keybindings::init(cx);
    ui::init(cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn test_execute_headless_diff_html_export_interactive_and_static() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let temp_dir = std::env::temp_dir().join(format!("xvw_headless_cli_test_{}_{}", std::process::id(), nanos));
        std::fs::create_dir_all(&temp_dir).expect("create temp test dir");

        let left_path = temp_dir.join("left.bin");
        let right_path = temp_dir.join("right.bin");
        std::fs::write(&left_path, b"HELLO_WORLD_0001\x00\x01\x02\x03").expect("write left");
        std::fs::write(&right_path, b"HELLO_X_RLD_0001\x00\x01\xff\x03").expect("write right");

        let settings = settings::Settings::default();

        // 1. Default interactive export
        let interactive_out = temp_dir.join("interactive.html");
        let args_interactive = LaunchArgs::parse_from_args([
            "--diff",
            &left_path.to_string_lossy(),
            &right_path.to_string_lossy(),
            "--export-html",
            &interactive_out.to_string_lossy(),
        ]);
        let (res_int, summary_int, open_after_int) = execute_headless_diff_html_export(&args_interactive, &settings).expect("interactive headless export");
        assert!(!open_after_int);
        assert!(res_int.bytes_written > 0);
        assert!(summary_int.contains("scope=context"));
        assert!(summary_int.contains("interactive=true"));
        let html_int = std::fs::read_to_string(&interactive_out).expect("read interactive html");
        assert!(html_int.contains("<!DOCTYPE html>"));
        assert!(html_int.contains("<script"));
        assert!(html_int.contains("data-layout=\"side-by-side\""));

        // 2. Static unified dark custom theme ("Tokyo Night") export
        let static_out = temp_dir.join("static.html");
        let args_static = LaunchArgs::parse_from_args([
            "--diff",
            &left_path.to_string_lossy(),
            &right_path.to_string_lossy(),
            "--export-html",
            &static_out.to_string_lossy(),
            "--diff-no-interactive",
            "--diff-layout",
            "unified",
            "--diff-theme",
            "Tokyo Night",
        ]);
        let (res_stat, summary_stat, open_after_stat) = execute_headless_diff_html_export(&args_static, &settings).expect("static headless export");
        assert!(!open_after_stat);
        assert!(res_stat.bytes_written > 0);
        assert!(summary_stat.contains("layout=unified"));
        assert!(summary_stat.contains("theme=Tokyo Night"));
        assert!(summary_stat.contains("interactive=false"));
        let html_stat = std::fs::read_to_string(&static_out).expect("read static html");
        assert!(html_stat.contains("<!DOCTYPE html>"));
        assert!(html_stat.contains("data-layout=\"unified\""));
        assert!(html_stat.contains("data-theme-mode=\"dark\""));
        assert!(html_stat.contains("color-scheme: dark;"));
        assert!(!html_stat.contains("data-set-theme"));
        assert!(!html_stat.contains("xvw v"));
        assert!(!html_stat.contains("Encoding:"));
        assert!(!html_stat.contains("Scope:"));
        assert!(!html_stat.contains("<script"));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
