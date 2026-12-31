import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import { recordFirstStart } from '../renamedFromLattice';
import { RenameNotice } from '../RenameNotice';

const heading = () => screen.queryByRole('heading', { name: 'Lattice is now Sourcework' });

describe('RenameNotice', () => {
  beforeEach(() => localStorage.clear());
  afterEach(() => {
    localStorage.clear();
    delete document.documentElement.dataset.platform;
  });

  it('is shown once to someone who used the app before', async () => {
    localStorage.setItem('layout.railCompact', '0');
    recordFirstStart();

    const first = render(<RenameNotice />);
    expect(heading()).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Got it' }));
    expect(heading()).not.toBeInTheDocument();
    first.unmount();

    recordFirstStart();
    render(<RenameNotice />);
    expect(heading()).not.toBeInTheDocument();
  });

  it('is never shown on a new install, whatever is saved later', () => {
    recordFirstStart();
    localStorage.setItem('layout.railCompact', '0');
    recordFirstStart();

    render(<RenameNotice />);
    expect(heading()).not.toBeInTheDocument();
  });

  it('warns about the uninstaller’s checkbox on Windows only', () => {
    localStorage.setItem('layout.railCompact', '0');
    document.documentElement.dataset.platform = 'windows';
    const windows = render(<RenameNotice />);
    expect(screen.getByText(/leave “Delete the application data” unticked/)).toBeInTheDocument();
    windows.unmount();

    document.documentElement.dataset.platform = 'macos';
    render(<RenameNotice />);
    expect(screen.queryByText(/unticked/)).not.toBeInTheDocument();
  });
});
