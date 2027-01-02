import { Loader2, Mic } from 'lucide-react';

import { cn } from '@/lib/dom/utils';

import type { VoicePhase } from '../model/voiceSession';

/** Where a voice conversation has got to, in the composer's corner. */
export const VOICE_STATUS: Record<Exclude<VoicePhase, 'off'>, string> = {
  starting: 'Starting…',
  listening: 'Listening…',
  hearing: 'Hearing you…',
  transcribing: 'Working out what you said…',
  thinking: 'Thinking…',
  speaking: 'Speaking · talk to interrupt',
};

/** Restrained monochrome 5-bar waveform weights for natural symmetric motion. */
const BAR_WEIGHTS = [0.45, 0.8, 1.0, 0.72, 0.4];

export interface VoiceWaveformProps {
  level: number;
  active: boolean;
  className?: string;
}

/**
 * Monochrome live audio level meter driven by Web Audio `AnalyserNode`.
 * Strictly GPU-composited (`transform: scaleY(...)`) with graceful static
 * idle baseline in headless/test environments.
 */
export function VoiceWaveform({ level, active, className }: VoiceWaveformProps) {
  const clamped = Math.max(0, Math.min(1, Number.isFinite(level) ? level : 0));
  return (
    <span
      aria-hidden="true"
      data-testid="voice-waveform"
      className={cn('inline-flex h-3.5 items-center gap-[2px]', className)}
    >
      {BAR_WEIGHTS.map((weight, index) => {
        const scale = active ? Math.max(0.22, Math.min(1, 0.22 + clamped * weight * 0.95)) : 0.22;
        return (
          <span
            key={index}
            className="h-full w-[2px] origin-center rounded-full bg-current transition-transform duration-75 ease-out motion-reduce:transition-none"
            style={{ transform: `scaleY(${scale.toFixed(2)})` }}
          />
        );
      })}
    </span>
  );
}

export interface VoiceTranscriptPillProps {
  phase: VoicePhase;
  audioLevel?: number;
  transcript?: string | null;
}

/**
 * Quiet monochrome pill inside the composer tray displaying live audio
 * activity and the recognized/interim transcript while a voice turn runs.
 */
export function VoiceTranscriptPill({
  phase,
  audioLevel = 0,
  transcript = null,
}: VoiceTranscriptPillProps) {
  if (phase === 'off') return null;
  const isListening = phase === 'listening' || phase === 'hearing';
  const showBar = isListening || phase === 'speaking';
  const hasText = Boolean(transcript && transcript.trim().length > 0);

  if (!showBar && !hasText) return null;

  return (
    <div
      data-testid="voice-transcript-pill"
      className="mx-3 mt-2.5 flex items-center gap-2 rounded-lg border border-border-subtle bg-surface-sunken/70 px-2.5 py-1.5 text-xs text-text-secondary"
    >
      <VoiceWaveform
        level={phase === 'hearing' ? Math.max(0.3, audioLevel) : audioLevel}
        active={isListening || phase === 'speaking'}
        className={isListening ? 'text-accent' : 'text-text-tertiary'}
      />
      <span className="min-w-0 flex-1 truncate">
        {hasText ? (
          <span className="text-text-primary">{transcript}</span>
        ) : (
          <span className="text-text-muted">{VOICE_STATUS[phase]}</span>
        )}
      </span>
    </div>
  );
}

/** The mic beside Send: one press starts a voice conversation, the next ends it. */
export function VoiceButton({
  phase,
  audioLevel = 0,
  onToggle,
}: {
  phase: VoicePhase;
  audioLevel?: number;
  onToggle: () => void;
}) {
  const on = phase !== 'off';
  const label = on ? 'End the voice conversation' : 'Start a voice conversation';
  const showLiveMeter = phase === 'listening' || phase === 'hearing';
  return (
    <button
      type="button"
      onClick={onToggle}
      aria-pressed={on}
      aria-label={label}
      title={label}
      className={cn(
        'pressable inline-flex h-8 w-8 items-center justify-center rounded-full transition-[background-color,color,scale] duration-fast',
        on
          ? 'bg-[hsl(var(--accent))] text-[hsl(var(--accent-fg))] hover:bg-[hsl(var(--accent-hover))]'
          : 'text-[hsl(var(--text-tertiary))] hover:bg-[hsl(var(--text-primary)/0.06)] hover:text-[hsl(var(--text-primary))]',
      )}
    >
      {phase === 'starting' ? (
        <Loader2 className="h-[15px] w-[15px] animate-spin" aria-hidden="true" />
      ) : showLiveMeter ? (
        <VoiceWaveform level={phase === 'hearing' ? Math.max(0.35, audioLevel) : audioLevel} active />
      ) : (
        <Mic
          className="h-[15px] w-[15px]"
          strokeWidth={1.8}
          aria-hidden="true"
        />
      )}
    </button>
  );
}
