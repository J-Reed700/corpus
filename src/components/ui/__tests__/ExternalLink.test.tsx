import { fireEvent, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { openExternalUrl } from '@/utils/ui/openExternalUrl';

import { ExternalLink } from '../ExternalLink';

vi.mock('@/utils/ui/openExternalUrl', () => ({
  openExternalUrl: vi.fn().mockResolvedValue(true),
}));

describe('ExternalLink', () => {
  beforeEach(() => {
    vi.mocked(openExternalUrl).mockClear();
  });

  it('opens http and https links via openExternalUrl and prevents webview navigation', async () => {
    const user = userEvent.setup();
    render(
      <ExternalLink href="https://huggingface.co/settings/tokens" className="link-class">
        Create token
      </ExternalLink>,
    );

    const link = screen.getByRole('link', { name: 'Create token' });
    expect(link).toHaveAttribute('href', 'https://huggingface.co/settings/tokens');
    expect(link).toHaveAttribute('target', '_blank');
    expect(link).toHaveAttribute('rel', 'noopener noreferrer');
    expect(link).toHaveClass('link-class');

    await user.click(link);
    expect(openExternalUrl).toHaveBeenCalledTimes(1);
    expect(openExternalUrl).toHaveBeenCalledWith('https://huggingface.co/settings/tokens');
  });

  it('blocks middle-click webview navigation', () => {
    render(<ExternalLink href="https://docs.docker.com/desktop/">Docker docs</ExternalLink>);

    const link = screen.getByRole('link', { name: 'Docker docs' });
    const auxEvent = new MouseEvent('auxclick', { bubbles: true, cancelable: true, button: 1 });
    fireEvent(link, auxEvent);

    expect(auxEvent.defaultPrevented).toBe(true);
    expect(openExternalUrl).not.toHaveBeenCalled();
  });

  it.each(['javascript:alert(1)', 'file:///etc/passwd', 'mailto:test@example.com', 'not-a-url'])(
    'shows unsafe or invalid href %s as plain text',
    (unsafeHref) => {
      render(<ExternalLink href={unsafeHref}>Unsafe</ExternalLink>);
      expect(screen.queryByRole('link')).not.toBeInTheDocument();
      expect(screen.getByText('Unsafe')).toBeInTheDocument();
    },
  );
});
