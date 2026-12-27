import { describe, expect, it } from 'vitest';
import { isSoftwareRenderer } from './renderer';

describe('software renderer detection', () => {
  it('recognises CPU emulation and leaves real GPUs alone', () => {
    for (const name of [
      'ANGLE (Google, Vulkan 1.3.0 (SwiftShader Device (Subzero)), SwiftShader driver)',
      'ANGLE (Microsoft, Microsoft Basic Render Driver Direct3D11 vs_5_0 ps_5_0, D3D11)',
      'llvmpipe (LLVM 15.0.7, 256 bits)',
    ]) expect(isSoftwareRenderer(name)).toBe(true);
    for (const name of ['ANGLE (NVIDIA, NVIDIA GeForce RTX 4070 Direct3D11 vs_5_0 ps_5_0, D3D11)', 'ANGLE (Intel, Intel(R) Iris(R) Xe Graphics Direct3D11)']) expect(isSoftwareRenderer(name)).toBe(false);
  });
});
