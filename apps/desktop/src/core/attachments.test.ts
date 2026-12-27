import { describe, expect, it } from 'vitest';
import { fitSize, isImageFile, isImagePath, splitDataUrl } from './attachments';

describe('attachments', () => {
  it('scales the longest side down to 1600 and never up', () => {
    expect(fitSize(3200, 1800)).toEqual({ width: 1600, height: 900 });
    expect(fitSize(1000, 4000)).toEqual({ width: 400, height: 1600 });
    expect(fitSize(800, 600)).toEqual({ width: 800, height: 600 });
    expect(fitSize(0, 10)).toEqual({ width: 0, height: 0 });
  });
  it('accepts image types and paths only', () => {
    expect(isImageFile({ type: 'image/png' })).toBe(true);
    expect(isImageFile({ type: 'text/html' })).toBe(false);
    expect(isImagePath('C:\Users\me\Desktop\shot.JPG')).toBe(true);
    expect(isImagePath('C:\Dev\project')).toBe(false);
  });
  it('splits data URLs', () => {
    expect(splitDataUrl('data:image/JPEG;base64,QUJD')).toEqual({ mime: 'image/jpeg', data: 'QUJD' });
    expect(splitDataUrl('not a url')).toBeNull();
  });
});
