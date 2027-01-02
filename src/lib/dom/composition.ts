/**
 * Whether an input method (Japanese, Chinese, Korean…) owns this key press.
 *
 * WebKit ends the composition before it reports the Enter that confirmed it, so
 * that key arrives with `isComposing` false. It still carries 229, the code for
 * "the input method handled it".
 */
export function isComposingKey(event: KeyboardEvent): boolean {
  return event.isComposing || event.keyCode === 229;
}
