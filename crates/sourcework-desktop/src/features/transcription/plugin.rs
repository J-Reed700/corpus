//! Transcription Plugin — on-device speech-to-text.

use tauri::{
    plugin::{Builder, TauriPlugin},
    Runtime, State,
};

use crate::features::transcription::commands as transcription_commands;
use crate::features::transcription::dto::{TranscribedSpeechDto, TranscriptionStatusDto};
use crate::interfaces::di::states::TranscriptionState;
use sourcework_core::shared::ipc::ApiError;

#[tauri::command]
#[specta::specta]
pub async fn transcribe_speech(
    pcm: String,
    state: State<'_, TranscriptionState>,
) -> Result<TranscribedSpeechDto, ApiError> {
    transcription_commands::transcribe_speech_impl(state.inner(), &pcm)
        .await
        .map_err(ApiError::from)
}

#[tauri::command]
#[specta::specta]
pub async fn get_transcription_status(
    state: State<'_, TranscriptionState>,
) -> Result<TranscriptionStatusDto, ApiError> {
    transcription_commands::get_transcription_status_impl(state.inner())
        .await
        .map_err(ApiError::from)
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("transcription")
        .invoke_handler(tauri::generate_handler![
            transcribe_speech,
            get_transcription_status
        ])
        .build()
}
