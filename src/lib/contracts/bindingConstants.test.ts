import { describe, expect, it } from 'vitest';

import { COURSE_DEPTHS, FILE_TYPES } from './bindingConstants';
import { COURSE_DEPTHS as BINDINGS_COURSE_DEPTHS, FILE_TYPES as BINDINGS_FILE_TYPES } from '../bindings';

describe('bindingConstants parity with generated bindings', () => {
  it('matches COURSE_DEPTHS exactly', () => {
    expect(COURSE_DEPTHS).toEqual(BINDINGS_COURSE_DEPTHS);
  });

  it('matches FILE_TYPES exactly', () => {
    expect(FILE_TYPES).toEqual(BINDINGS_FILE_TYPES);
  });
});
