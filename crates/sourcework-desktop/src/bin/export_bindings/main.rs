//! TypeScript Bindings Generator
//!
//! Standalone binary that generates TypeScript type definitions for registered
//! Specta-compatible plugin commands.
//!
//! # Output
//!
//! Creates `src/lib/bindings.ts` with:
//! - TypeScript wrappers and DTOs for the registered plugin commands, each
//!   invoking its plugin route (`plugin:<plugin>|<command>`)
//! - Auto-exported DTOs from command signatures
//! - The registered constants, in name order
//! - A deterministic generated header
//!
//! and `src/shared/ipc/routes.generated.ts`, the plugin that owns each command,
//! which the renderer's transport invokes through.
//!
//! `--check` compares both against the committed files and writes neither.

mod contracts;
mod routes;
mod settings;

use specta_typescript::{BigIntExportBehavior, Typescript};
use std::path::{Path, PathBuf};

/// The types of these commands, for `tauri_specta::Builder::commands`.
///
/// `tauri_specta::collect_commands!` also compiles Tauri's handler of every
/// command it lists. Nothing here answers a command, and compiling several
/// hundred handlers made this the slowest program of the workspace to build.
macro_rules! command_types {
    ($($commands:tt)*) => {
        tauri_specta::internal::command::<tauri::Wry, _>(
            |_| false,
            specta::function::collect_functions![$($commands)*],
        )
    };
}

fn normalize_generated_bindings(generated: &str) -> Result<String, String> {
    let generated =
        settings::normalize_settings_output(generated).map_err(|error| error.to_string())?;
    let generated = constants_in_name_order(&generated)?;
    let normalized = generated
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n");
    Ok(format!("{normalized}\n"))
}

/// The bindings with their constants in name order. tauri-specta keeps
/// constants in a `HashMap`, so each run would otherwise write them in an
/// order of its own, and `--check` would find the committed file stale.
fn constants_in_name_order(generated: &str) -> Result<String, String> {
    const START: &str = "/** user-defined constants **/";
    const END: &str = "/** user-defined types **/";
    let (before, rest) = generated
        .split_once(START)
        .ok_or("The bindings have no constants block.")?;
    let (block, after) = rest
        .split_once(END)
        .ok_or("The bindings' constants block has no end.")?;
    let mut constants: Vec<&str> = block
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    if let Some(line) = constants
        .iter()
        .find(|line| !line.starts_with("export const "))
    {
        return Err(format!(
            "A constant of the bindings is not one line: {line}"
        ));
    }
    constants.sort_unstable();
    Ok(format!(
        "{before}{START}\n\n{}\n\n{END}{after}",
        constants.join("\n")
    ))
}

/// Where `generated` and `committed` first differ, as a 1-based line number
/// and the two lines; `None` when they are the same text. Compared line by
/// line, so a CRLF checkout on Windows matches LF output; a missing line is
/// reported against an empty one.
fn first_difference(generated: &str, committed: &str) -> Option<(usize, String, String)> {
    let mut generated_lines = generated.lines();
    let mut committed_lines = committed.lines();
    let mut line_number = 0usize;
    loop {
        line_number += 1;
        match (generated_lines.next(), committed_lines.next()) {
            (None, None) => return None,
            (generated, committed) if generated == committed => {}
            (generated, committed) => {
                return Some((
                    line_number,
                    generated.unwrap_or_default().to_string(),
                    committed.unwrap_or_default().to_string(),
                ));
            }
        }
    }
}

fn main() {
    let check_only = std::env::args().skip(1).any(|arg| arg == "--check");
    if let Err(error) = run(check_only) {
        eprintln!("✗ {error}");
        std::process::exit(1);
    }
}

/// The two generated files and their contents, rendered from the commands.
fn render(workspace_root: &Path) -> Result<Vec<(PathBuf, String)>, String> {
    // Build the tauri_specta builder with all plugin commands.
    // rustfmt::skip: command_types! parses each entry as a `path`, and
    // rustfmt would split the turbofish on the generic command across lines.
    #[rustfmt::skip]
    let builder =
        tauri_specta::Builder::<tauri::Wry>::new().commands(command_types![
            sourcework::features::explorer::plugin::explorer_pick_folder::<tauri::Wry>,
            sourcework::features::explorer::plugin::explorer_resolve_root,
            sourcework::features::explorer::plugin::explorer_list_dir,
            sourcework::features::explorer::plugin::explorer_read_file,
            sourcework::features::explorer::plugin::explorer_read_file_bytes,
            sourcework::features::explorer::plugin::explorer_save_file,
            sourcework::features::explorer::plugin::explorer_locate_file,
            sourcework::features::explorer::plugin::explorer_search,
            sourcework::features::explorer::plugin::set_conversation_explorer_root,
            sourcework::features::explorer::plugin::explorer_index_open,
            sourcework::features::explorer::plugin::explorer_index_close,
            sourcework::features::explorer::plugin::explorer_index_status,
            sourcework::features::explorer::plugin::explorer_index_rebuild,
            sourcework::features::explorer::plugin::explorer_folders_list,
            sourcework::features::explorer::plugin::explorer_folder_rename,
            sourcework::features::explorer::plugin::explorer_folder_set_pinned,
            sourcework::features::explorer::plugin::explorer_folder_set_last_thread,
            sourcework::features::explorer::plugin::explorer_folder_set_settings,
            sourcework::features::explorer::plugin::explorer_folder_delete_index,
            sourcework::features::explorer::plugin::explorer_folder_remove,
            sourcework::features::git_review::plugin::git_review_pick_file::<tauri::Wry>,
            sourcework::features::git_review::plugin::git_review_pick_folder::<tauri::Wry>,
            sourcework::features::git_review::plugin::git_review_open_repository,
            sourcework::features::git_review::plugin::git_review_list_refs,
            sourcework::features::git_review::plugin::git_review_list_commits,
            sourcework::features::git_review::plugin::git_review_create,
            sourcework::features::git_review::plugin::git_review_list,
            sourcework::features::git_review::plugin::git_review_get,
            sourcework::features::git_review::plugin::git_review_set_comparison,
            sourcework::features::git_review::plugin::git_review_refresh,
            sourcework::features::git_review::plugin::git_review_rename,
            sourcework::features::git_review::plugin::git_review_set_state,
            sourcework::features::git_review::plugin::git_review_delete,
            sourcework::features::git_review::plugin::git_review_set_lens,
            sourcework::features::git_review::plugin::git_review_lenses,
            sourcework::features::git_review::plugin::git_review_save_lens,
            sourcework::features::git_review::plugin::git_review_delete_lens,
            sourcework::features::git_review::plugin::git_review_pick_rubric_file::<tauri::Wry>,
            sourcework::features::git_review::plugin::git_review_read_rubric_file,
            sourcework::features::git_review::plugin::git_review_files,
            sourcework::features::git_review::plugin::git_review_file_diff,
            sourcework::features::git_review::plugin::git_review_file_at,
            sourcework::features::git_review::plugin::git_review_set_viewed,
            sourcework::features::git_review::plugin::git_review_presets,
            sourcework::features::git_review::plugin::git_review_save_preset,
            sourcework::features::git_review::plugin::git_review_delete_preset,
            sourcework::features::git_review::plugin::git_review_reorder_presets,
            sourcework::features::git_review::plugin::git_review_repository_settings,
            sourcework::features::git_review::plugin::git_review_set_repository_settings,
            sourcework::features::git_review::plugin::git_review_discussions,
            sourcework::features::git_review::plugin::git_review_add_discussion,
            sourcework::features::git_review::plugin::git_review_add_comment,
            sourcework::features::git_review::plugin::git_review_edit_comment,
            sourcework::features::git_review::plugin::git_review_delete_comment,
            sourcework::features::git_review::plugin::git_review_set_discussion_state,
            sourcework::features::git_review::plugin::git_review_accept_drafts,
            sourcework::features::git_review::plugin::git_review_dismiss_drafts,
            sourcework::features::git_review::plugin::git_review_interdiff,
            sourcework::features::git_review::plugin::git_review_watch,
            sourcework::features::git_review::plugin::git_review_unwatch,
            sourcework::features::git_review::plugin::git_review_bind_conversation,
            sourcework::features::git_review::plugin::git_review_compose_handoff,
            sourcework::features::git_review::plugin::git_review_mark_sent,
            sourcework::features::git_review::plugin::git_review_compose_ai_pass,
            sourcework::features::git_review::plugin::git_review_export_markdown,
            sourcework::features::git_review::plugin::git_review_start_ai_pass,
            sourcework::features::git_review::plugin::git_review_cancel_ai_pass,
            sourcework::features::git_review::plugin::git_review_forge_hosts,
            sourcework::features::git_review::plugin::git_review_save_forge_host,
            sourcework::features::git_review::plugin::git_review_remove_forge_host,
            sourcework::features::git_review::plugin::git_review_test_forge_host,
            sourcework::features::git_review::plugin::git_review_forge_projects,
            sourcework::features::git_review::plugin::git_review_list_change_requests,
            sourcework::features::git_review::plugin::git_review_open_change_request,
            sourcework::features::git_review::plugin::git_review_change_request,
            sourcework::features::git_review::plugin::git_review_timeline,
            sourcework::features::git_review::plugin::git_review_sync_forge,
            sourcework::features::git_review::plugin::git_review_load_remote_image,
            sourcework::features::git_review::plugin::git_review_set_publish_mode,
            sourcework::features::git_review::plugin::git_review_comment_now,
            sourcework::features::git_review::plugin::git_review_submit_forge_review,
            sourcework::features::git_review::plugin::git_review_set_forge_resolved,
            sourcework::features::git_review::plugin::git_review_post_timeline_comment,
            sourcework::features::hub::plugin::hub_list_proposals,
            sourcework::features::hub::plugin::hub_pending_proposal_count,
            sourcework::features::hub::plugin::hub_accept_proposal,
            sourcework::features::hub::plugin::hub_reject_proposal,
            sourcework::features::hub::plugin::hub_accept_owner_proposals,
            sourcework::features::hub::plugin::hub_list_clients,
            sourcework::features::hub::plugin::hub_create_client,
            sourcework::features::hub::plugin::hub_update_client_grant,
            sourcework::features::hub::plugin::hub_rotate_client_token,
            sourcework::features::hub::plugin::hub_revoke_client,
            sourcework::features::hub::plugin::hub_preview_client_access,
            sourcework::features::hub::plugin::hub_preview_memory_access,
            sourcework::features::hub::plugin::hub_list_vaults,
            sourcework::features::hub::plugin::hub_preview_sensitivity_change,
            sourcework::features::hub::plugin::hub_preview_default_sensitivity_change,
            sourcework::features::hub::plugin::hub_set_space_sensitivity,
            sourcework::features::hub::plugin::hub_set_default_vault_sensitivity,
            sourcework::features::hub::plugin::hub_set_uplink_space,
            sourcework::features::hub::plugin::hub_get_host_status,
            sourcework::features::hub::plugin::hub_save_host_config,
            sourcework::features::hub::plugin::hub_start_host,
            sourcework::features::hub::plugin::hub_stop_host,
            sourcework::features::hub::plugin::hub_get_spoke_status,
            sourcework::features::hub::plugin::hub_save_spoke_config,
            sourcework::features::hub::plugin::hub_test_hub_connection,
            sourcework::features::hub::plugin::hub_uplink_document,
            sourcework::features::hub::plugin::hub_start_pull_sync,
            sourcework::features::hub::plugin::hub_list_audit_entries,
            sourcework::features::hub::plugin::hub_export_audit_jsonl::<tauri::Wry>,
            sourcework::features::hub::plugin::hub_get_document_provenance,
            sourcework::features::hub::plugin::hub_get_staging_status,
            sourcework::features::hub::plugin::hub_sweep_staged_blobs,
            sourcework::features::memory::plugin::memory_list_catalog,
            sourcework::features::memory::plugin::memory_get_summary_counts,
            sourcework::features::memory::plugin::memory_list_targets,
            sourcework::features::memory::plugin::memory_get_detail,
            sourcework::features::memory::plugin::memory_create,
            sourcework::features::memory::plugin::memory_apply_command,
            sourcework::features::memory::plugin::memory_bulk_command,
            sourcework::features::learning::plugin::get_learning_plan,
            sourcework::features::learning::plugin::get_learning_portability_workspace,
            sourcework::features::learning::plugin::export_learning_pack,
            sourcework::features::learning::plugin::pick_learning_pack_file::<tauri::Wry>,
            sourcework::features::learning::plugin::preview_learning_pack_import,
            sourcework::features::learning::plugin::apply_learning_pack_import,
            sourcework::features::learning::plugin::cancel_learning_pack_import_preview,
            sourcework::features::learning::plugin::save_learning_pack_as::<tauri::Wry>,
            sourcework::features::learning::plugin::export_all_learning_packs::<tauri::Wry>,
            sourcework::features::learning::plugin::preview_learning_curriculum_revision,
            sourcework::features::learning::plugin::accept_learning_curriculum_revision,
            sourcework::features::learning::plugin::discard_learning_curriculum_revision,
            sourcework::features::learning::plugin::start_learning_diagnostic,
            sourcework::features::learning::plugin::submit_learning_diagnostic,
            sourcework::features::learning::plugin::skip_learning_diagnostic,
            sourcework::features::learning::plugin::start_learning_generation_job,
            sourcework::features::learning::plugin::cancel_learning_generation_job,
            sourcework::features::learning::plugin::retry_learning_generation_job,
            sourcework::features::learning::plugin::prioritize_learning_generation_job,
            sourcework::features::learning::plugin::reset_learning_lesson_preparation,
            sourcework::features::learning::plugin::get_learning_generation_job,
            sourcework::features::learning::plugin::list_learning_programs,
            sourcework::features::learning::plugin::get_learning_program,
            sourcework::features::learning::plugin::get_learning_lesson_evidence,
            sourcework::features::learning::plugin::get_learning_program_verifier_audit,
            sourcework::features::learning::plugin::set_learning_program_verifier_audit,
            sourcework::features::learning::plugin::get_learning_lesson_audit,
            sourcework::features::learning::plugin::audit_learning_lesson_now,
            sourcework::features::learning::plugin::get_learning_outline_evidence,
            sourcework::features::learning::plugin::generate_learning_program,
            sourcework::features::learning::plugin::cancel_learning_outline,
            sourcework::features::learning::plugin::repair_learning_outline,
            sourcework::features::learning::plugin::list_learning_outline_runs,
            sourcework::features::learning::plugin::accept_learning_program,
            sourcework::features::learning::plugin::prepare_learning_lesson,
            sourcework::features::learning::plugin::prepare_learning_module,
            sourcework::features::learning::plugin::prepare_learning_lessons,
            sourcework::features::learning::plugin::get_learning_course_plan,
            sourcework::features::learning::plugin::plan_learning_course,
            sourcework::features::learning::plugin::edit_learning_course_plan_entry,
            sourcework::features::learning::plugin::change_learning_course_plan_entries,
            sourcework::features::learning::plugin::undo_learning_course_plan_entry,
            sourcework::features::learning::plugin::prepare_learning_ahead,
            sourcework::features::learning::plugin::complete_learning_lesson,
            sourcework::features::learning::plugin::delete_learning_program,
            sourcework::features::learning::plugin::get_learning_memory,
            sourcework::features::learning::plugin::ensure_learning_lesson_note,
            sourcework::features::learning::plugin::generate_learning_card_drafts,
            sourcework::features::learning::plugin::save_learning_card_draft,
            sourcework::features::learning::plugin::accept_learning_card_draft,
            sourcework::features::learning::plugin::discard_learning_card_draft,
            sourcework::features::learning::plugin::get_learning_canvas_workspace,
            sourcework::features::learning::plugin::create_learning_canvas,
            sourcework::features::learning::plugin::save_learning_canvas,
            sourcework::features::learning::plugin::create_learning_canvas_snapshot,
            sourcework::features::learning::plugin::restore_learning_canvas_snapshot,
            sourcework::features::learning::plugin::get_learning_source_workspace,
            sourcework::features::learning::plugin::get_learning_source_version,
            sourcework::features::learning::plugin::search_learning_sources,
            sourcework::features::learning::plugin::add_learning_web_source,
            sourcework::features::learning::plugin::add_learning_document_source,
            sourcework::features::learning::plugin::add_learning_text_source,
            sourcework::features::learning::plugin::refresh_learning_source,
            sourcework::features::learning::plugin::adopt_learning_source_version,
            sourcework::features::learning::plugin::update_learning_source_policy,
            sourcework::features::learning::plugin::delete_learning_source,
            sourcework::features::learning::plugin::reimport_learning_source,
            sourcework::features::learning::plugin::create_learning_source_selector,
            sourcework::features::learning::plugin::get_learning_source_selector,
            sourcework::features::learning::plugin::match_learning_source_selector,
            sourcework::features::learning::plugin::search_learning_sources_semantically,
            sourcework::features::learning::plugin::course_index_status,
            sourcework::features::learning::plugin::course_index_open,
            sourcework::features::learning::plugin::course_index_close,
            sourcework::features::learning::plugin::get_learning_lesson_claim_review,
            sourcework::features::learning::plugin::resolve_learning_claim,
            sourcework::features::learning::plugin::resolve_learning_claims,
            sourcework::features::learning::plugin::remove_learning_teaching_sentences,
            sourcework::features::learning::plugin::attach_learning_claim_evidence,
            sourcework::features::learning::plugin::attach_learning_lesson_source,
            sourcework::features::learning::plugin::settle_learning_teaching_findings,
            sourcework::features::learning::plugin::resume_learning_lesson_review,
            sourcework::features::learning::plugin::capture_learning_source_snapshot,
            sourcework::features::learning::plugin::get_learning_checker_accuracy,
            sourcework::features::learning::plugin::export_learning_checker_examples::<tauri::Wry>,
            sourcework::features::learning::plugin::get_learning_source_trust,
            sourcework::features::learning::plugin::set_source_trust_override,
            sourcework::features::learning::plugin::clear_source_trust_override,
            sourcework::features::learning::plugin::list_source_trust_overrides,
            sourcework::features::learning::plugin::get_source_trust_calibration,
            sourcework::features::learning::plugin::reassess_learning_source_trust,
            sourcework::features::learning::plugin::reprofile_learning_claim,
            sourcework::features::learning::plugin::export_provenance_eval_examples::<tauri::Wry>,
            sourcework::features::learning::plugin::get_learning_recall_workspace,
            sourcework::features::learning::plugin::save_learning_recall_card,
            sourcework::features::learning::plugin::decide_learning_recall_duplicate,
            sourcework::features::learning::plugin::review_learning_recall_card,
            sourcework::features::learning::plugin::get_learning_practice_workspace,
            sourcework::features::learning::plugin::get_learning_practice_profile,
            sourcework::features::learning::plugin::save_learning_practice_profile,
            sourcework::features::learning::plugin::get_practice_fit,
            sourcework::features::learning::plugin::check_practice_fit,
            sourcework::features::learning::plugin::get_learning_practice_session,
            sourcework::features::learning::plugin::start_learning_practice_session,
            sourcework::features::learning::plugin::save_learning_practice_artifact,
            sourcework::features::learning::plugin::change_learning_practice_mode,
            sourcework::features::learning::plugin::open_learning_practice_source,
            sourcework::features::learning::plugin::request_learning_tutor_response,
            sourcework::features::learning::plugin::reveal_learning_practice_solution,
            sourcework::features::learning::plugin::submit_learning_practice_attempt,
            sourcework::features::learning::plugin::accept_learning_practice_proposal,
            sourcework::features::learning::plugin::reject_learning_practice_proposal,
            sourcework::features::learning::plugin::get_learning_assessment_form,
            sourcework::features::learning::plugin::save_learning_assessment_response,
            sourcework::features::learning::plugin::interrupt_learning_assessment_form,
            sourcework::features::learning::plugin::submit_learning_assessment_form,
            sourcework::features::learning::plugin::accept_learning_follow_up,
            sourcework::features::learning::plugin::dismiss_learning_follow_up,
            sourcework::features::learning::plugin::get_learning_quiz_overview,
            sourcework::features::learning::plugin::update_learning_quiz_settings,
            sourcework::features::learning::plugin::prepare_learning_quiz_bank,
            sourcework::features::learning::plugin::start_learning_quiz,
            sourcework::features::learning::plugin::resume_learning_quiz_grading,
            sourcework::features::learning::plugin::contest_learning_quiz_grade,
            sourcework::features::learning::plugin::override_learning_quiz_grade,
            sourcework::features::learning::plugin::report_learning_quiz_item,
            sourcework::features::learning::plugin::add_learning_quiz_misses_to_recall,
            sourcework::features::learning::plugin::get_learning_practical_workspace,
            sourcework::features::learning::plugin::get_learning_practical_draft,
            sourcework::features::learning::plugin::save_learning_practical_draft,
            sourcework::features::learning::plugin::get_learning_runtime_catalog,
            sourcework::features::learning::plugin::prepare_learning_runtime_preset,
            sourcework::features::learning::plugin::save_learning_runtime_profile,
            sourcework::features::learning::plugin::generate_learning_practical_activity,
            sourcework::features::learning::plugin::start_learning_practical_run,
            sourcework::features::learning::plugin::cancel_learning_practical_run,
            sourcework::features::learning::plugin::start_learning_simulation,
            sourcework::features::learning::plugin::send_learning_simulation_turn,
            sourcework::features::learning::plugin::finish_learning_simulation,
            sourcework::features::learning::plugin::list_study_decks,
            sourcework::features::learning::plugin::get_study_deck,
            sourcework::features::learning::plugin::generate_study_deck,
            sourcework::features::learning::plugin::generate_conversation_study_deck,
            sourcework::features::learning::plugin::review_study_card,
            sourcework::features::learning::plugin::delete_study_deck,
            sourcework::features::learning::plugin::set_study_deck_target,
            sourcework::features::learning::plugin::create_interview_study_deck,
            sourcework::features::learning::plugin::create_study_deck,
            sourcework::features::learning::plugin::add_study_card,
            sourcework::features::learning::plugin::delete_study_card,
            sourcework::features::learning::plugin::set_study_card_format,
            sourcework::features::learning::plugin::set_study_card_suspended,
            sourcework::features::learning::plugin::reset_study_card_progress,
            sourcework::features::learning::plugin::create_learning_tangent,
            sourcework::features::learning::plugin::list_learning_tangents,
            sourcework::interfaces::commands::tutor_chat::create_tutor_chat,
            sourcework::features::learning::plugin::start_course_drill,
            sourcework::features::learning::plugin::submit_code_review,
            sourcework::features::learning::plugin::code_review_result,
            sourcework::features::learning::plugin::regrade_code_review,
            sourcework::features::learning::plugin::code_review_languages,
            sourcework::features::learning::plugin::course_drills,
            sourcework::features::learning::plugin::start_practice_build,
            sourcework::features::learning::plugin::cancel_practice_build,
            sourcework::features::learning::plugin::start_practice_session,
            sourcework::features::learning::plugin::get_practice_session,
            sourcework::features::learning::plugin::list_practice_sessions,
            sourcework::features::learning::plugin::move_practice_stage,
            sourcework::features::learning::plugin::check_coding_example,
            sourcework::features::learning::plugin::remove_coding_example,
            sourcework::features::learning::plugin::check_practice_piece,
            sourcework::features::learning::plugin::run_coding_input,
            sourcework::features::learning::plugin::ask_practice_hint,
            sourcework::features::learning::plugin::send_practice_turn,
            sourcework::features::learning::plugin::respond_practice_session,
            sourcework::features::learning::plugin::observe_practice_draft,
            sourcework::features::learning::plugin::set_practice_clock,
            sourcework::features::learning::plugin::set_practice_setting,
            sourcework::features::learning::plugin::reveal_practice_solution,
            sourcework::features::learning::plugin::finish_practice_session,
            sourcework::features::learning::plugin::practice_due,
            sourcework::features::learning::plugin::deepen_learning_section,
            sourcework::features::learning::plugin::critique_lesson_response,
            // Model management plugin
            sourcework::features::model_management::plugin::commands::download_model,
            sourcework::features::model_management::plugin::commands::check_first_run_status,
            sourcework::features::model_management::plugin::commands::download_default_embedding_model,
            sourcework::features::model_management::plugin::commands::list_leftover_embedding_files,
            sourcework::features::model_management::plugin::commands::remove_leftover_embedding_files,
            sourcework::features::model_management::plugin::commands::delete_model,
            sourcework::features::model_management::plugin::commands::get_model_download_path::<tauri::Wry>,
            sourcework::features::model_management::plugin::commands::list_downloaded_models,
            sourcework::features::model_management::plugin::commands::is_model_already_downloaded,
            sourcework::features::model_management::plugin::commands::set_active_embedding_model,
            sourcework::features::model_management::plugin::commands::set_active_chat_model,
            sourcework::features::model_management::plugin::commands::get_active_chat_model,
            sourcework::features::model_management::plugin::commands::get_active_embedding_model,
            sourcework::features::model_management::plugin::commands::get_active_models,
            sourcework::features::model_management::plugin::commands::clear_active_chat_model,
            sourcework::features::model_management::plugin::commands::clear_active_embedding_model,
            sourcework::features::model_management::plugin::commands::set_active_utility_model,
            sourcework::features::model_management::plugin::commands::clear_active_utility_model,
            sourcework::features::model_management::plugin::commands::warm_up_active_chat_model,
            sourcework::features::model_management::plugin::commands::warm_up_active_utility_model,
            sourcework::features::model_management::plugin::commands::warm_up_learning_model,
            sourcework::features::model_management::plugin::commands::unload_local_model,
            sourcework::features::model_management::plugin::commands::list_loaded_models,
            sourcework::features::model_management::plugin::commands::warmup_status,
            sourcework::features::model_management::plugin::commands::last_learning_window_shortfall,
            // Catalog/discovery commands
            sourcework::features::model_management::commands::detect_system_capabilities,
            sourcework::features::model_management::commands::recommend_chat_models,
            sourcework::features::model_management::commands::read_model_fits,
            sourcework::features::model_management::commands::get_compatible_models,
            sourcework::features::model_management::commands::get_all_recommended_models,
            sourcework::features::model_management::commands::search_model_catalog,
            sourcework::features::model_management::commands::get_model_variants,
            sourcework::features::model_management::commands::refresh_model_catalog,
            sourcework::features::model_management::commands::clear_model_catalog_cache,
            sourcework::features::model_management::commands::get_model_catalog_stats,
            // Search plugin
            sourcework::features::search::commands::search_documents,
            sourcework::features::search::commands::search_fast,
            sourcework::features::search::commands::semantic_search,
            sourcework::features::search::commands::hybrid_search,
            sourcework::features::search::commands::find_similar,
            sourcework::features::search::commands::find_similar_documents,
            sourcework::features::search::commands::search_with_recency,
            sourcework::features::search::commands::batch_search,
            sourcework::features::search::plugin::reranker_status,
            sourcework::features::search::plugin::download_reranker,
            sourcework::features::search::plugin::remove_reranker,
            sourcework::features::function_calling::plugin::list_available_functions,
            sourcework::features::function_calling::plugin::get_function_stats,
            sourcework::features::qa::plugin::check_llm_health,
            sourcework::features::conversation::plugin::chat_with_conversation,
            sourcework::features::conversation::commands::images::attach_message_images,
            sourcework::features::conversation::commands::images::release_message_images,
            sourcework::features::conversation::commands::images::restage_message_image,
            sourcework::features::conversation::plugin::generate_chat_starters,
            sourcework::features::conversation::plugin::regenerate_response,
            sourcework::features::conversation::plugin::truncate_conversation_after,
            sourcework::features::conversation::plugin::fork_conversation,
            sourcework::features::conversation::plugin::create_conversation_tangent,
            sourcework::features::conversation::plugin::list_conversation_tangents,
            sourcework::features::conversation::plugin::create_code_tangent,
            sourcework::features::conversation::plugin::list_code_tangents,
            sourcework::features::conversation::plugin::list_code_tangent_summaries,
            sourcework::features::conversation::plugin::promote_conversation_tangent,
            sourcework::features::conversation::plugin::continue_in_new_conversation,
            sourcework::features::conversation::plugin::compact_conversation,
            sourcework::features::conversation::plugin::cancel_conversation_compaction,
            sourcework::features::conversation::plugin::get_conversation_memory,
            sourcework::features::conversation::plugin::manage_knowledge,
            sourcework::features::settings::plugin::set_cloud_api_key,
            sourcework::features::settings::plugin::remove_cloud_api_key,
            // Additional public IPC contracts (use the same signatures as runtime).
            sourcework::features::file::commands::open_file,
            sourcework::features::file::commands::open_file_by_id,
            sourcework::features::file::commands::read_file_content,
            sourcework::features::file::commands::read_file_bytes,
            sourcework::features::file::commands::show_in_folder,
            sourcework::interfaces::commands::document_list::get_document,
            sourcework::features::compare::plugin::compare_documents,
            sourcework::features::compare::plugin::cancel_compare_documents,
            sourcework::features::references::plugin::create_passage_reference,
            sourcework::features::references::plugin::list_passage_references,
            sourcework::features::references::plugin::update_passage_reference,
            sourcework::features::references::plugin::delete_passage_reference,
            // File plugin
            sourcework::interfaces::commands::indexing::index_file,
            sourcework::interfaces::commands::indexing::index_directory,
            sourcework::interfaces::commands::indexing::remove_indexed_file,
            sourcework::features::file::plugin::commands::list_all_documents,
            sourcework::interfaces::commands::indexing::get_indexing_stats,
            sourcework::interfaces::commands::indexing::get_index_progress,
            sourcework::interfaces::commands::indexing::cancel_indexing,
            sourcework::interfaces::commands::indexing::pause_indexing,
            sourcework::interfaces::commands::indexing::resume_indexing,
            sourcework::interfaces::commands::indexing::clear_indexing_failure,
            sourcework::interfaces::commands::indexing::reindex_file,
            sourcework::interfaces::commands::indexing::delete_document,
            sourcework::interfaces::commands::indexing::rename_document,
            sourcework::features::file::plugin::commands::get_file_path_by_id,
            sourcework::features::file::plugin::commands::get_indexed_folders,
            sourcework::features::file::plugin::commands::get_folder_documents,
            sourcework::features::file::plugin::commands::get_indexing_activities,
            sourcework::features::file::plugin::commands::get_recent_documents,
            // Credentials Plugin (7 commands)
            // Health Plugin (5 commands)
            sourcework::features::health::plugin::commands::health_check,
            sourcework::features::health::plugin::commands::get_system_stats,
            sourcework::features::health::plugin::commands::get_version,
            sourcework::features::health::plugin::commands::initialize_database,
            sourcework::features::health::plugin::commands::get_backend_logs,
            // Tags Plugin (5 commands)
            sourcework::features::tags::plugin::get_all_tags_with_counts,
            sourcework::features::tags::plugin::get_document_tags,
            sourcework::features::tags::plugin::apply_tags,
            sourcework::features::tags::plugin::remove_tag_from_document,
            sourcework::features::tags::plugin::generate_tags_for_document,
            // Favorites Plugin (4 commands)
            sourcework::features::favorites::plugin::add_favorite,
            sourcework::features::favorites::plugin::remove_favorite,
            sourcework::features::favorites::plugin::get_favorites,
            sourcework::features::favorites::plugin::is_favorite,
            // Cache Plugin (5 commands)
            sourcework::features::cache::commands::clear_cache,
            sourcework::features::cache::commands::get_cache_stats,
            sourcework::features::cache::commands::get_cache_metrics,
            sourcework::features::cache::commands::clear_search_cache,
            // Embeddings Plugin (4 commands)
            sourcework::features::embedding::plugin::generate_embedding,
            sourcework::features::embedding::plugin::generate_embeddings_batch,
            sourcework::features::embedding::plugin::get_embedding_model_info,
            // HuggingFace Plugin (4 commands)
            sourcework::features::huggingface::plugin::set_huggingface_token,
            sourcework::features::huggingface::plugin::get_huggingface_token_status,
            sourcework::features::huggingface::plugin::delete_huggingface_token,
            // Extraction Plugin (4 commands)
            sourcework::features::extraction::plugin::parse_wikilinks,
            sourcework::features::extraction::plugin::extract_document_title,
            sourcework::features::extraction::plugin::resolve_wikilink,
            sourcework::features::extraction::plugin::extract_and_resolve_links,
            // Conversation plugin
            sourcework::features::conversation::plugin::create_conversation,
            sourcework::features::conversation::plugin::set_conversation_model_choice,
            sourcework::features::conversation::plugin::get_conversation,
            sourcework::features::conversation::plugin::list_conversations,
            sourcework::features::conversation::plugin::delete_conversation,
            sourcework::features::conversation::plugin::get_conversation_messages,
            sourcework::features::conversation::plugin::rename_conversation,
            // Chat commands accept a Tauri Window for streaming and are not
            // representable by tauri-specta's standalone collector.
            sourcework::features::conversation::plugin::create_conversation_space,
            sourcework::features::conversation::plugin::list_conversation_spaces,
            sourcework::features::conversation::plugin::create_journal,
            sourcework::features::conversation::plugin::list_journals,
            sourcework::features::conversation::plugin::update_journal,
            sourcework::features::conversation::plugin::archive_journal,
            sourcework::features::conversation::plugin::delete_journal,
            sourcework::features::conversation::plugin::list_conversation_space_members,
            sourcework::features::conversation::plugin::upsert_conversation_space_member,
            sourcework::features::conversation::plugin::remove_conversation_space_member,
            sourcework::features::conversation::plugin::update_conversation_space,
            sourcework::features::conversation::plugin::archive_conversation_space,
            sourcework::features::conversation::plugin::move_conversation_to_space,
            sourcework::features::conversation::plugin::add_conversation_to_journal,
            sourcework::features::conversation::plugin::remove_conversation_from_journal,
            sourcework::features::conversation::plugin::list_space_documents,
            sourcework::features::conversation::plugin::list_conversation_linked_documents,
            sourcework::features::conversation::plugin::remove_conversation_linked_document,
            sourcework::features::conversation::plugin::add_conversation_web_source,
            sourcework::features::conversation::plugin::list_conversation_web_sources,
            sourcework::features::conversation::plugin::remove_conversation_web_source,
            sourcework::features::conversation::plugin::list_document_space_memberships,
            sourcework::features::conversation::plugin::add_documents_to_library,
            sourcework::features::conversation::plugin::set_document_space_membership,
            sourcework::features::conversation::plugin::set_documents_space_membership,
            sourcework::features::conversation::plugin::set_conversation_saved,
            sourcework::features::conversation::plugin::set_conversation_bookmarked,
            sourcework::features::conversation::plugin::set_conversation_pinned,
            sourcework::features::conversation::plugin::set_conversation_archived,
            sourcework::features::conversation::plugin::bookmark_conversation_message,
            sourcework::features::conversation::plugin::unbookmark_conversation_message,
            sourcework::features::conversation::plugin::delete_conversation_message,
            sourcework::features::conversation::plugin::list_message_bookmarks,
            sourcework::features::conversation::plugin::list_conversations_explorer,
            sourcework::features::conversation::plugin::list_journal_conversations,
            sourcework::features::conversation::plugin::set_journal_entry_pinned,
            sourcework::features::conversation::plugin::list_journal_entry_pins,
            sourcework::features::conversation::plugin::synthesize_journal_entries,
            sourcework::features::conversation::plugin::list_journal_syntheses,
            sourcework::features::conversation::plugin::get_journal_synthesis_result,
            sourcework::features::conversation::plugin::mark_journal_synthesis_applied,
            sourcework::features::conversation::plugin::dismiss_journal_synthesis,
            sourcework::features::conversation::plugin::retry_journal_synthesis,
            // Batch plugin
            sourcework::features::batch::plugin::batch_import_files,
            sourcework::features::batch::plugin::batch_import_urls,
            sourcework::features::batch::plugin::get_batch_status,
            sourcework::features::batch::plugin::cancel_batch,
            sourcework::features::batch::plugin::get_batch_history,
            sourcework::features::batch::plugin::delete_batch_job,
            sourcework::features::batch::plugin::retry_failed_items,
            sourcework::features::jobs::plugin::list_jobs,
            sourcework::features::edits::plugin::open_content_edit,
            sourcework::features::edits::plugin::preview_content_edit,
            sourcework::features::edits::plugin::apply_content_edit,
            sourcework::features::edits::plugin::revert_content_edit,
            sourcework::features::edits::plugin::get_content_edit_history,
            sourcework::features::edits::plugin::list_content_edits,
            sourcework::features::activity::plugin::activity_snapshot,
            // Backup Plugin (7 commands)
            sourcework::features::backup::plugin::plugin_create_backup,
            sourcework::features::backup::plugin::plugin_restore_backup,
            sourcework::features::backup::plugin::plugin_list_backups,
            sourcework::features::backup::plugin::plugin_export_markdown,
            sourcework::features::backup::plugin::plugin_export_json,
            sourcework::features::backup::plugin::plugin_get_archive_status,
            sourcework::features::backup::plugin::plugin_begin_archive_setup,
            sourcework::features::backup::plugin::plugin_confirm_archive_setup,
            sourcework::features::backup::plugin::plugin_choose_archive_destination::<tauri::Wry>,
            sourcework::features::backup::plugin::plugin_set_archive_keep_count,
            sourcework::features::backup::plugin::plugin_set_archive_passphrase,
            sourcework::features::backup::plugin::plugin_rotate_recovery_code,
            sourcework::features::backup::plugin::plugin_disable_archive,
            sourcework::features::backup::plugin::plugin_create_archive_now,
            sourcework::features::backup::plugin::plugin_restore_archive::<tauri::Wry>,
            // Daily notes plugin
            sourcework::features::daily_notes::plugin::list_workspace_notes,
            sourcework::features::daily_notes::plugin::create_workspace_note,
            sourcework::features::daily_notes::plugin::update_workspace_note,
            sourcework::features::daily_notes::plugin::capture_reference,
            sourcework::features::daily_notes::plugin::delete_workspace_note,
            sourcework::features::daily_notes::plugin::get_today_note,
            sourcework::features::daily_notes::plugin::quick_capture,
            sourcework::features::daily_notes::plugin::get_daily_notes_range,
            sourcework::features::daily_notes::plugin::get_previous_daily_note,
            sourcework::features::daily_notes::plugin::get_next_daily_note,
            sourcework::features::daily_notes::plugin::update_daily_note_content,
            // Download lifecycle plugin
            sourcework::features::download::plugin::start_model_download,
            sourcework::features::download::plugin::pause_download,
            sourcework::features::download::plugin::resume_download,
            sourcework::features::download::plugin::cancel_download,
            sourcework::features::download::plugin::retry_download,
            sourcework::features::download::plugin::remove_download,
            sourcework::features::download::plugin::clear_completed_downloads,
            sourcework::features::download::plugin::get_download_status,
            sourcework::features::download::plugin::list_downloads,
            sourcework::features::download::plugin::start_vision_projector_download,
            // Mentions plugin
            sourcework::features::mentions::plugin::extract_mentions,
            sourcework::features::mentions::plugin::search_mentions,
            sourcework::features::mentions::plugin::get_mentions_for_document,
            sourcework::features::mentions::plugin::get_backlinks_for_mention,
            sourcework::features::mentions::plugin::get_mentions_by_type,
            sourcework::features::mentions::plugin::create_mention,
            sourcework::features::mentions::plugin::delete_mention,
            // Settings plugin
            sourcework::interfaces::commands::cloud_models::list_cloud_models,
            sourcework::interfaces::commands::cloud_models::get_model_limits,
            sourcework::features::settings::plugin::test_ollama_connection,
            sourcework::features::settings::plugin::save_remote_auth_header_value,
            sourcework::features::settings::plugin::get_remote_auth_header_status,
            sourcework::interfaces::commands::model_setup::test_llama_cpp_connection,
            sourcework::features::settings::plugin::test_custom_tool,
            sourcework::features::settings::plugin::get_settings,
            sourcework::features::settings::plugin::update_settings,
            sourcework::features::settings::plugin::reset_settings,
            sourcework::features::settings::plugin::export_settings,
            sourcework::features::settings::plugin::import_settings,
            sourcework::features::settings::plugin::save_text_file::<tauri::Wry>,
            sourcework::features::settings::plugin::save_binary_file::<tauri::Wry>,
            sourcework::features::settings::plugin::open_text_file::<tauri::Wry>,
            sourcework::features::settings::plugin::add_watch_folder,
            sourcework::features::settings::plugin::remove_watch_folder,
            // Web and vault plugins
            sourcework::features::web::plugin::ingest_web_url,
            sourcework::features::web::plugin::fetch_url_preview,
            sourcework::features::web::plugin::extract_article,
            sourcework::features::web::plugin::read_web_page,
            sourcework::features::web::plugin::get_web_page_snapshot,
            sourcework::features::web::plugin::capture_web_page_snapshot,
            sourcework::features::web::plugin::list_web_page_snapshots,
            sourcework::features::web::plugin::get_sources_status,
            sourcework::features::web::plugin::save_source_key,
            sourcework::features::web::plugin::remove_source_key,
            sourcework::features::web::plugin::saved_web_article,
            sourcework::features::web::plugin::check_sourcing_address,
            sourcework::features::vault::plugin::rescan_vault,
            sourcework::features::vault::plugin::list_vault_conflicts,
            sourcework::features::vault::plugin::dismiss_vault_conflicts,
            // Updates Plugin (2 commands)
            sourcework::features::updates::plugin::check_for_updates,
            sourcework::features::updates::plugin::get_version_info,
            // Corpus plugin (6 commands)
            sourcework::features::corpus::plugin::corpus_list_sources,
            sourcework::features::corpus::plugin::corpus_list_entries,
            sourcework::features::corpus::plugin::corpus_read_entry,
            sourcework::features::corpus::plugin::corpus_read_entry_bytes,
            sourcework::features::corpus::plugin::corpus_search_source,
            sourcework::features::corpus::plugin::corpus_reveal_entry,
            // Corpus-shape plugin
            sourcework::features::file::plugin::commands::get_corpus_shape,
            sourcework::features::file::plugin::commands::list_conversations_citing_document,
            sourcework::features::file::custom_collections::commands::list_custom_collections,
            sourcework::features::file::custom_collections::commands::create_custom_collection,
            sourcework::features::file::custom_collections::commands::rename_custom_collection,
            sourcework::features::file::custom_collections::commands::move_custom_collection,
            sourcework::features::file::custom_collections::commands::delete_custom_collection,
            sourcework::features::file::custom_collections::commands::add_documents_to_custom_collection,
            sourcework::features::file::custom_collections::commands::remove_documents_from_custom_collection,
            sourcework::features::corpus_shape::commands::cluster_vault_run::<tauri::Wry>,
            sourcework::features::corpus_shape::commands::list_clusters,
            // Transcription plugin (2 commands)
            sourcework::features::transcription::plugin::transcribe_speech,
            sourcework::features::transcription::plugin::get_transcription_status,
            sourcework::features::speech::plugin::get_speech_status,
            sourcework::features::speech::plugin::synthesize_speech,
        ])
        .constant("FILE_TYPES", sourcework_core::domain::value_objects::FileFormat::all().to_vec())
        .constant("COURSE_DEPTHS", sourcework_learning::planning::course_depth::course_depth_sizes())
        .constant("COURSE_TURN_EFFECTS", sourcework_learning::tutor::course_turn_effects())
        .typ::<sourcework::features::conversation::chat::ChatResponse>()
        .typ::<sourcework::features::conversation::chat::ChatStreamEventDto>()
        .typ::<sourcework::features::conversation::chat::RetrievalTraceDto>()
        // Event payloads of the frozen web snapshot feature.
        .typ::<sourcework::features::web::snapshots::WebPageSnapshotChangedEvent>()
        .typ::<sourcework::features::web::snapshots::WebPageSnapshotLinkEvent>()
        // The payload of `git-review://changed`: an event, so no command returns it.
        .typ::<sourcework_core::application::contracts::git_review::ReviewChangedDto>()
        // Review lens DTOs for lens configuration and saved-lens management.
        .typ::<sourcework_core::application::contracts::git_review::ReviewLensDto>()
        .typ::<sourcework_core::application::contracts::git_review::SavedReviewLensDto>()
        .typ::<sourcework_core::application::contracts::git_review::SaveReviewLensInputDto>()
        // The payload of `indexing://progress`: an event, so no command returns it.
        .typ::<sourcework::features::indexing::engine::progress::IndexProgress>()
        // Persisted in `metadata.turn` rather than returned by a command, so it
        // reaches no signature on its own and has to be named here.
        .typ::<sourcework::features::conversation::chat::TurnRecordDto>()
        .typ::<sourcework::features::conversation::chat::ToolPreferences>()
        // What the constant `COURSE_TURN_EFFECTS` lists: no command signature reaches it.
        .typ::<sourcework_learning::tutor::CourseTurnEffect>()
        // What `PracticeSessionDto.work` and `PracticeDebriefDto.work` hold for the program kind: the session's
        // wire carries them as JSON, so no command signature reaches them.
        .typ::<sourcework_learning::practice::kinds::program::dto::ProgramWorkDto>()
        .typ::<sourcework_learning::practice::kinds::program::dto::ProgramRunDto>()
        .typ::<sourcework_learning::practice::kinds::program::dto::ProgramHintMarkDto>()
        .typ::<sourcework_learning::practice::kinds::program::dto::ProgramDebriefWorkDto>();

    let bindings = builder
        .export_str(
            Typescript::default()
                .header(
                    "// Auto-generated TypeScript bindings for Sourcework plugins\n\
                     // DO NOT EDIT - generated by crates/sourcework-desktop/src/bin/export_bindings/main.rs\n\
                     // To regenerate: cargo run --features bindings-export --bin export_bindings\n\
                     // @ts-nocheck\n\
                     // tauri-specta currently emits runtime helpers unused by this app; declarations\n\
                     // exported from this file remain type-checked at their use sites.",
                )
                .bigint(BigIntExportBehavior::Number),
        )
        .map_err(|error| format!("Error generating bindings: {error}"))?;
    let bindings = normalize_generated_bindings(&bindings)?;

    let capabilities_path = workspace_root
        .join("crates")
        .join("sourcework-desktop")
        .join("capabilities")
        .join("main.json");
    let capabilities = std::fs::read_to_string(&capabilities_path)
        .map_err(|error| format!("cannot read {}: {error}", capabilities_path.display()))?;
    let owners = routes::command_owners(&capabilities)?;
    let (bindings, command_routes) = routes::qualify_commands(&bindings, &owners)?;
    let bindings = format!("{bindings}\n{}", contracts::render_contracts(&bindings)?);

    Ok(vec![
        (
            workspace_root.join("src").join("lib").join("bindings.ts"),
            bindings,
        ),
        (
            workspace_root
                .join("src")
                .join("shared")
                .join("ipc")
                .join("routes.generated.ts"),
            routes::render_routes(&command_routes),
        ),
    ])
}

fn run(check_only: bool) -> Result<(), String> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest_dir.ancestors().nth(2).ok_or_else(|| {
        format!(
            "unable to determine workspace root from {}",
            manifest_dir.display()
        )
    })?;
    let outputs = render(workspace_root)?;

    if !check_only {
        for (path, contents) in &outputs {
            std::fs::write(path, contents)
                .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
            println!("Generated {}", path.display());
        }
        return Ok(());
    }

    let mut stale = false;
    for (path, generated) in &outputs {
        let committed = std::fs::read_to_string(path)
            .map_err(|error| format!("cannot read committed {}: {error}", path.display()))?;
        if let Some((line, generated, committed)) = first_difference(generated, &committed) {
            stale = true;
            eprintln!(
                "{} is stale. First difference at line {line}:\n  generated: {generated}\n  committed: {committed}",
                path.display()
            );
        }
    }
    if stale {
        return Err(
            "TypeScript bindings are stale. Run `cargo run --features bindings-export --bin export_bindings`."
                .to_string(),
        );
    }
    println!("TypeScript bindings are up to date.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::first_difference;

    /// The Windows CI failure: same bindings, checked out with CRLF endings.
    #[test]
    fn a_crlf_checkout_of_the_same_bindings_is_not_stale() {
        let generated = "export type A = string\nexport type B = number\n";
        let committed = "export type A = string\r\nexport type B = number\r\n";
        assert_eq!(first_difference(generated, committed), None);
    }

    #[test]
    fn a_real_difference_is_reported_with_its_line() {
        let generated = "export type A = string\nexport type B = number\n";
        let committed = "export type A = string\nexport type B = boolean\n";
        assert_eq!(
            first_difference(generated, committed),
            Some((
                2,
                "export type B = number".to_string(),
                "export type B = boolean".to_string()
            ))
        );
    }

    /// A command added in Rust but not yet regenerated shows up as extra lines.
    #[test]
    fn bindings_that_only_differ_in_length_are_stale() {
        let generated = "export type A = string\nexport type B = number\n";
        let committed = "export type A = string\n";
        assert_eq!(
            first_difference(generated, committed),
            Some((2, "export type B = number".to_string(), String::new()))
        );
    }

    #[test]
    fn constants_come_out_in_name_order_whatever_order_they_were_written_in() -> Result<(), String>
    {
        let written = "/** user-defined constants **/\n\nexport const ZEBRA = 3 as const;\nexport const ALPHA = 1 as const;\n\n/** user-defined types **/\n";
        assert_eq!(
            super::constants_in_name_order(written)?,
            "/** user-defined constants **/\n\nexport const ALPHA = 1 as const;\nexport const ZEBRA = 3 as const;\n\n/** user-defined types **/\n"
        );
        Ok(())
    }

    /// tauri-specta writes its constants in an order of its own each run; the
    /// bindings list them by name, so two runs write the same file.
    #[test]
    fn generated_constants_are_listed_by_name() -> Result<(), String> {
        let bindings = tauri_specta::Builder::<tauri::Wry>::new()
            .constant("ZEBRA", 3)
            .constant("ALPHA", 1)
            .constant("MIDDLE", 2)
            .export_str(super::Typescript::default().bigint(super::BigIntExportBehavior::Number))
            .map_err(|error| format!("Error generating bindings: {error}"))?;
        let normalized = super::normalize_generated_bindings(&bindings)?;
        let at = |name: &str| {
            normalized
                .find(&format!("export const {name} = "))
                .ok_or_else(|| format!("{name} is not exported: {normalized}"))
        };
        assert!(at("ALPHA")? < at("MIDDLE")? && at("MIDDLE")? < at("ZEBRA")?);
        Ok(())
    }

    #[test]
    fn read_file_bytes_command_is_generated_and_qualified_as_array_buffer() -> Result<(), String> {
        let builder = tauri_specta::Builder::<tauri::Wry>::new().commands(command_types![
            sourcework::features::file::commands::read_file_content,
            sourcework::features::file::commands::read_file_bytes,
            sourcework::features::file::commands::show_in_folder,
        ]);
        let bindings = builder
            .export_str(super::Typescript::default().bigint(super::BigIntExportBehavior::Number))
            .map_err(|error| format!("Error generating bindings: {error}"))?;
        let normalized = super::normalize_generated_bindings(&bindings)?;
        let capabilities = r#"{
            "permissions": [
                "file:allow-read-file-content",
                "file:allow-read-file-bytes",
                "file:allow-show-in-folder"
            ]
        }"#;
        let owners = super::routes::command_owners(capabilities)?;
        let (qualified, routes) = super::routes::qualify_commands(&normalized, &owners)?;
        let contracts = super::contracts::render_contracts(&qualified)?;

        assert_eq!(
            routes.get("read_file_bytes").map(String::as_str),
            Some("file")
        );
        assert!(qualified.contains(
            "async readFileBytes(path: string) : Promise<Result<ArrayBuffer, ApiError>>"
        ));
        assert!(qualified.contains("TAURI_INVOKE(\"plugin:file|read_file_bytes\", { path })"));
        assert!(contracts.contains("\tread_file_bytes: { path: string };\n"));
        assert!(contracts.contains("\tread_file_bytes: ArrayBuffer;\n"));
        Ok(())
    }
}
