import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { VOICE_STATUS, VoiceButton, VoiceTranscriptPill } from './VoiceButton';

import type { VoicePhase } from '../model/voiceSession';

describe('VoiceButton', () => {
  it('offers to start a conversation when off', () => {
    const onToggle = vi.fn();
    render(<VoiceButton phase="off" onToggle={onToggle} />);

    const button = screen.getByRole('button', { name: 'Start a voice conversation' });
    expect(button).toHaveAttribute('aria-pressed', 'false');
    fireEvent.click(button);
    expect(onToggle).toHaveBeenCalledOnce();
  });

  it.each(Object.keys(VOICE_STATUS) as Array<Exclude<VoicePhase, 'off'>>)('can always be pressed to end it while %s', (phase) => {
    const onToggle = vi.fn();
    render(<VoiceButton phase={phase} audioLevel={0.5} onToggle={onToggle} />);

    const button = screen.getByRole('button', { name: 'End the voice conversation' });
    expect(button).toHaveAttribute('aria-pressed', 'true');
    expect(button).toBeEnabled();
    fireEvent.click(button);
    expect(onToggle).toHaveBeenCalledOnce();
  });

  it('renders a monochrome waveform meter while listening or hearing', () => {
    render(<VoiceButton phase="hearing" audioLevel={0.6} onToggle={vi.fn()} />);
    expect(screen.getByTestId('voice-waveform')).toBeInTheDocument();
  });

  it('shows interim transcript text inside VoiceTranscriptPill', () => {
    render(<VoiceTranscriptPill phase="thinking" audioLevel={0} transcript="What is a monad?" />);
    expect(screen.getByTestId('voice-transcript-pill')).toHaveTextContent('What is a monad?');
  });
});
