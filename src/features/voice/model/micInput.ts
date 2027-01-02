import micCaptureWorklet from './micCapture.worklet?worker&url';
import { MIC_CAPTURE_PROCESSOR } from './micProcessor';

export type MicFailure = 'denied' | 'missing' | 'busy' | 'unsupported' | 'failed';

const FAILURE_MESSAGES: Record<MicFailure, string> = {
  denied: 'Microphone access is off. Enable it in system privacy settings, then try again.',
  missing: 'No microphone found. Connect one and try again.',
  busy: 'Microphone is busy or blocked. Check other apps or privacy settings.',
  unsupported: 'Microphone is unavailable in this window.',
  failed: 'Couldn’t start the microphone. Try again.',
};

/** Why the microphone can't be used, in words for the reader. */
export class MicError extends Error {
  constructor(readonly failure: MicFailure) {
    super(FAILURE_MESSAGES[failure]);
    this.name = 'MicError';
  }
}

function failureOf(error: unknown): MicFailure {
  const name = error instanceof Error ? error.name : '';
  if (name === 'NotAllowedError' || name === 'SecurityError') return 'denied';
  if (name === 'NotFoundError' || name === 'OverconstrainedError') return 'missing';
  if (name === 'NotReadableError' || name === 'AbortError') return 'busy';
  return 'failed';
}

/** The echo canceller is what lets the mic stay open while a reply plays. */
const SPEECH_CONSTRAINTS: MediaStreamConstraints = {
  audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: true, channelCount: 1 },
  video: false,
};

export interface MicHandlers {
  /** One frame of 16 kHz mono PCM. */
  onFrame: (_frame: Float32Array) => void;
  /** The microphone went away: unplugged, or taken back in the system's settings. */
  onLost: () => void;
  /** Optional normalized 0..1 audio level sampled from Web Audio AnalyserNode. */
  onLevel?: (_level: number) => void;
}

export interface OpenMic {
  stop: () => void;
}

interface MicEnvironment {
  media?: Pick<MediaDevices, 'getUserMedia'>;
  createContext: () => AudioContext;
  createCapture: (_context: AudioContext) => AudioWorkletNode;
}

const browser = (): MicEnvironment => ({
  media: navigator.mediaDevices,
  createContext: () => new AudioContext(),
  createCapture: (context) => new AudioWorkletNode(context, MIC_CAPTURE_PROCESSOR),
});

/** Opens the microphone, or throws a {@link MicError} saying why it can't. */
export async function openMic({ onFrame, onLost, onLevel }: MicHandlers, environment: MicEnvironment = browser()): Promise<OpenMic> {
  if (!environment.media) throw new MicError('unsupported');
  let stream: MediaStream;
  try {
    stream = await environment.media.getUserMedia(SPEECH_CONSTRAINTS);
  } catch (error) {
    throw new MicError(failureOf(error));
  }

  const tracks = stream.getAudioTracks();
  let context: AudioContext | null = null;
  let meterRaf: number | null = null;
  const stopMeter = () => {
    if (meterRaf !== null && typeof cancelAnimationFrame === 'function') {
      cancelAnimationFrame(meterRaf);
      meterRaf = null;
    }
  };
  const release = () => {
    stopMeter();
    for (const track of tracks) {
      track.onended = null;
      track.stop();
    }
    void context?.close();
  };

  try {
    context = environment.createContext();
    await context.audioWorklet.addModule(micCaptureWorklet);
    if (context.state === 'suspended') await context.resume();
    const source = context.createMediaStreamSource(stream);
    const capture = environment.createCapture(context);
    capture.port.onmessage = (event: MessageEvent<Float32Array>) => onFrame(event.data);
    source.connect(capture);
    // A node with nothing downstream is never pulled. It writes no output, so this is silent.
    capture.connect(context.destination);

    // Optional live audio level meter via Web Audio AnalyserNode (graceful fallback in tests/headless).
    let analyser: AnalyserNode | null = null;
    if (onLevel && typeof context.createAnalyser === 'function' && typeof requestAnimationFrame === 'function') {
      analyser = context.createAnalyser();
      analyser.fftSize = 256;
      analyser.smoothingTimeConstant = 0.65;
      source.connect(analyser);
      const buffer = new Float32Array(analyser.fftSize);
      const sample = () => {
        if (!analyser) return;
        analyser.getFloatTimeDomainData(buffer);
        let sum = 0;
        for (let i = 0; i < buffer.length; i += 1) {
          sum += buffer[i] * buffer[i];
        }
        const rms = Math.sqrt(sum / buffer.length);
        // Compress typical speech RMS (0.01..0.25) smoothly into 0..1.
        onLevel(Math.min(1, rms * 5.5));
        meterRaf = requestAnimationFrame(sample);
      };
      meterRaf = requestAnimationFrame(sample);
    }

    for (const track of tracks) track.onended = onLost;

    return {
      stop: () => {
        stopMeter();
        capture.port.onmessage = null;
        if (analyser) {
          analyser.disconnect();
          analyser = null;
        }
        source.disconnect();
        capture.disconnect();
        release();
      },
    };
  } catch {
    release();
    throw new MicError('failed');
  }
}
