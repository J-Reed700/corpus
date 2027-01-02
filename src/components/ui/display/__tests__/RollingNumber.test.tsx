import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { RollingNumber } from '../RollingNumber';

describe('RollingNumber', () => {
  it('renders formatted integers and non-numeric telemetry cleanly in jsdom', () => {
    const { rerender } = render(<RollingNumber value="1,234" />);
    expect(screen.getByText('1,234')).toBeInTheDocument();

    rerender(<RollingNumber value="28 MB" />);
    expect(screen.getByText('28 MB')).toBeInTheDocument();

    rerender(<RollingNumber value="Never" />);
    expect(screen.getByText('Never')).toBeInTheDocument();
  });
});
