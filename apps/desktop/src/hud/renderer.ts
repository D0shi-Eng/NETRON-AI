/**
 * هل على الجهاز معالج رسوميات حقيقي؟ محاكاة WebGL على المعالج (SwiftShader، Microsoft Basic Render، llvmpipe)
 * تستهلك نواة كاملة لمشهد زخرفي، فتُعرض النواة الضوئية بـ CSS بدلاً منه.
 */

const SOFTWARE = /swiftshader|basic render|llvmpipe|softpipe|software/i;

export function isSoftwareRenderer(name: string): boolean {
  return SOFTWARE.test(name);
}

let answer: boolean | undefined;

/** نتيجة واحدة لعمر الصفحة. لا WebGL = لا مشهد ثلاثي الأبعاد. */
export function has3d(): boolean {
  if (answer !== undefined) return answer;
  answer = false;
  try {
    const gl = document.createElement('canvas').getContext('webgl2');
    if (gl) {
      const info = gl.getExtension('WEBGL_debug_renderer_info');
      answer = !isSoftwareRenderer(String(gl.getParameter(info ? info.UNMASKED_RENDERER_WEBGL : gl.RENDERER)));
      gl.getExtension('WEBGL_lose_context')?.loseContext();
    }
  } catch {
    // السياق مرفوض: يبقى البديل
  }
  return answer;
}
