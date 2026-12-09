// @vitest-environment jsdom
import { render, screen } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import { VersionFooter } from './VersionFooter';

it('shows the build commit and UTC build time', () => {
  vi.stubGlobal('__KPMPL_BUILD_SHA__', 'abcdef123456');
  vi.stubGlobal('__KPMPL_BUILD_TIME__', '2026-12-09T12:00:00Z');

  render(<VersionFooter />);

  expect(screen.getByText(/abcdef123456/)).toBeTruthy();
  expect(screen.getByText(/2026-12-09T12:00:00Z/)).toBeTruthy();
});

afterEach(() => vi.unstubAllGlobals());
