import { render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { RollingNumber } from '../RollingNumber';

vi.mock('@number-flow/react', () => ({
  default: ({ value, ...rest }: { value: number }) => <span data-testid="number-flow" data-value={value} {...rest} />,
}));

const prototype = HTMLElement.prototype as unknown as Record<string, unknown>;
const ownInternals = Object.getOwnPropertyDescriptor(prototype, 'attachInternals');

afterEach(() => {
  if (ownInternals) Object.defineProperty(prototype, 'attachInternals', ownInternals);
  else delete prototype.attachInternals;
});

describe('RollingNumber', () => {
  it('rolls whole numbers where the browser can, and leaves units as text', () => {
    Object.defineProperty(prototype, 'attachInternals', { configurable: true, value: () => ({}) });
    const { rerender } = render(<RollingNumber value="1,234" />);
    const rolling = screen.getByTestId('number-flow');
    expect(rolling).toHaveAttribute('data-value', '1234');
    expect(rolling).toHaveAccessibleName('1,234');

    rerender(<RollingNumber value="28 MB" />);
    expect(screen.queryByTestId('number-flow')).toBeNull();
    expect(screen.getByText('28 MB')).toBeInTheDocument();
  });

  it('renders formatted integers and non-numeric telemetry as text where it cannot', () => {
    delete prototype.attachInternals;
    const { rerender } = render(<RollingNumber value="1,234" />);
    expect(screen.getByText('1,234')).toBeInTheDocument();

    rerender(<RollingNumber value="28 MB" />);
    expect(screen.getByText('28 MB')).toBeInTheDocument();

    rerender(<RollingNumber value="Never" />);
    expect(screen.getByText('Never')).toBeInTheDocument();
  });
});
