export { ListenButton } from './components/ListenButton';
export {
  READ_ALOUD_SETTINGS,
  SPEECH_STATUS_QUERY_KEY,
  stopSpeaking,
  useSpeaker,
  useSpeechPlayback,
  useSpeechStatusQuery,
  useStopSpeechOnChange,
  useStopSpeechOnLeave,
} from './hooks/useSpeech';
export { speechPlayer } from './model/speechPlayer';
export { speechSentences } from './model/speechText';
export { SPEEDS, useSpeechPrefsStore } from './stores/speechPrefsStore';
