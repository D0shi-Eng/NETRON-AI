/**
 * «حارس نترون»: النواة المرئية الأصلية لنترون.
 * بلورة هولوغرافية مضلّعة، شبكة عصبية تسري فيها النبضات، حلقات جيروسكوبية،
 * ومنصة إسقاط بشعاع ضوئي. كل العناصر تتفاعل مع مستوى الصوت وحالة المساعد.
 * يمكن استبدال البلورة بشخصية ثلاثية الأبعاد من ملف ‎.glb‎ يختاره المستخدم.
 */

import { Canvas, useFrame, useThree } from '@react-three/fiber';
import { Bloom, EffectComposer } from '@react-three/postprocessing';
import { Component, Suspense, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import * as THREE from 'three';
import { GLTFLoader } from 'three/examples/jsm/loaders/GLTFLoader.js';
import type { CoreMode } from '../core/types';
import { has3d } from './renderer';

export interface SentinelProps {
  accent: string;
  accent2: string;
  amp: number;
  mode: CoreMode;
  bloom: number;
  particles: boolean;
  reducedMotion: boolean;
  /** النافذة ظاهرة: لا رسم وهي مصغّرة أو مخفية. */
  visible: boolean;
  /** تعذّر تحميل الشخصية المخصصة: تعود البلورة. */
  onCharacterError?: () => void;
  /** رابط كائن لملف ‎.glb‎ مخصص؛ إن وُجد يحل محل البلورة. */
  characterUrl?: string | null;
}

/* ------------------------------------------------------------ مواد مشتركة */

const holoVert = `
varying vec3 vN; varying vec3 vW; varying vec3 vView;
void main() {
  vec4 world = modelMatrix * vec4(position, 1.0);
  vW = world.xyz;
  vN = normalize(mat3(modelMatrix) * normal);
  vView = normalize(cameraPosition - world.xyz);
  gl_Position = projectionMatrix * viewMatrix * world;
}`;

const holoFrag = `
uniform float uTime; uniform float uAmp; uniform vec3 uA; uniform vec3 uB; uniform float uOpacity;
varying vec3 vN; varying vec3 vW; varying vec3 vView;
void main() {
  float fres = pow(1.0 - max(dot(normalize(vN), normalize(vView)), 0.0), 2.2);
  float scan = smoothstep(0.0, 0.04, abs(fract(vW.y * 6.0 - uTime * 0.8) - 0.5));
  float band = 1.0 - smoothstep(0.0, 0.08, abs(vW.y - (sin(uTime * 0.9) * 1.1)));
  vec3 col = mix(uA * 0.08, uA * 0.9, fres) + uB * band * 0.55;
  col *= 0.6 + 0.4 * scan + uAmp * 0.8;
  float alpha = clamp((0.03 + fres * 0.55 + band * 0.25) * uOpacity, 0.0, 1.0);
  gl_FragColor = vec4(col, alpha);
}`;

function useHoloMaterial(accent: string, accent2: string, opacity = 1) {
  const material = useMemo(
    () =>
      new THREE.ShaderMaterial({
        vertexShader: holoVert,
        fragmentShader: holoFrag,
        uniforms: {
          uTime: { value: 0 },
          uAmp: { value: 0 },
          uA: { value: new THREE.Color(accent) },
          uB: { value: new THREE.Color(accent2) },
          uOpacity: { value: opacity },
        },
        transparent: true,
        depthWrite: false,
        side: THREE.DoubleSide,
        blending: THREE.AdditiveBlending,
      }),
    // اللون يُحدَّث في كل إطار، فلا نعيد إنشاء المادة عند تغيره
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [],
  );
  useEffect(() => {
    (material.uniforms.uA.value as THREE.Color).set(accent);
    (material.uniforms.uB.value as THREE.Color).set(accent2);
  }, [accent, accent2, material]);
  useEffect(() => () => material.dispose(), [material]);
  return material;
}

/* ------------------------------------------------------------ البلورة */

function Crystal({ accent, accent2, amp, mode, speed }: { accent: string; accent2: string; amp: number; mode: CoreMode; speed: number }) {
  const group = useRef<THREE.Group>(null);
  const inner = useRef<THREE.Mesh>(null);
  const shell = useHoloMaterial(accent, accent2);
  const geometry = useMemo(() => {
    // بلورة مضلّعة ممدودة رأسياً: هوية نترون
    const g = new THREE.OctahedronGeometry(0.95, 1);
    g.scale(0.78, 1.25, 0.78);
    return g;
  }, []);
  const edges = useMemo(() => new THREE.EdgesGeometry(geometry, 1), [geometry]);
  const level = useRef(0);
  useFrame((state, delta) => {
    level.current = THREE.MathUtils.damp(level.current, amp, 7, delta);
    const t = state.clock.elapsedTime;
    shell.uniforms.uTime.value = t;
    shell.uniforms.uAmp.value = level.current;
    if (group.current) {
      group.current.rotation.y += delta * (0.35 + level.current * 1.6) * speed;
      group.current.position.y = Math.sin(t * 1.1) * 0.06 * speed + 0.15;
      const pulse = 1 + level.current * 0.16 + (mode === 'thinking' ? Math.sin(t * 8) * 0.025 : 0);
      group.current.scale.setScalar(THREE.MathUtils.damp(group.current.scale.x, pulse, 6, delta));
    }
    if (inner.current) {
      inner.current.rotation.x -= delta * 0.9 * speed;
      inner.current.rotation.z += delta * 0.6 * speed;
    }
  });
  return (
    <group ref={group}>
      <mesh geometry={geometry} material={shell} />
      <lineSegments geometry={edges}>
        <lineBasicMaterial color={accent} transparent opacity={0.9} blending={THREE.AdditiveBlending} />
      </lineSegments>
      <mesh ref={inner}>
        <icosahedronGeometry args={[0.32, 0]} />
        <meshBasicMaterial color={mode === 'thinking' ? accent2 : accent} wireframe transparent opacity={0.9} />
      </mesh>
      <mesh>
        <sphereGeometry args={[0.11, 20, 20]} />
        <meshBasicMaterial color="#e8fbff" />
      </mesh>
    </group>
  );
}

/* ------------------------------------------------------------ الشبكة العصبية */

const latticeVert = `
attribute float aPhase;
varying float vPhase; varying float vY;
void main() { vPhase = aPhase; vY = position.y; gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }`;

const latticeFrag = `
uniform float uTime; uniform float uAmp; uniform vec3 uA; uniform vec3 uB;
varying float vPhase; varying float vY;
void main() {
  float pulse = pow(0.5 + 0.5 * sin(vPhase * 6.2831 - uTime * (2.0 + uAmp * 6.0)), 8.0);
  vec3 col = mix(uA * 0.25, mix(uA, uB, 0.35), pulse);
  gl_FragColor = vec4(col, 0.28 + pulse * (0.8 + uAmp));
}`;

/** يبني عقداً على كرة ويصل كل عقدة بأقرب جيرانها؛ مرحلة كل خط تحدد مرور النبضة. */
function buildLattice(count: number, radius: number) {
  const nodes: THREE.Vector3[] = [];
  const golden = Math.PI * (3 - Math.sqrt(5));
  for (let i = 0; i < count; i += 1) {
    const y = 1 - (i / (count - 1)) * 2;
    const r = Math.sqrt(1 - y * y);
    const theta = golden * i;
    nodes.push(new THREE.Vector3(Math.cos(theta) * r * radius, y * radius * 1.15, Math.sin(theta) * r * radius));
  }
  const positions: number[] = [];
  const phases: number[] = [];
  nodes.forEach((node, i) => {
    const near = nodes
      .map((other, j) => ({ j, d: node.distanceTo(other) }))
      .filter((n) => n.j > i)
      .sort((a, b) => a.d - b.d)
      .slice(0, 2);
    near.forEach(({ j }) => {
      const other = nodes[j];
      positions.push(node.x, node.y, node.z, other.x, other.y, other.z);
      const base = (node.y + radius) / (radius * 2);
      phases.push(base, base + 0.08);
    });
  });
  const lines = new THREE.BufferGeometry();
  lines.setAttribute('position', new THREE.Float32BufferAttribute(positions, 3));
  lines.setAttribute('aPhase', new THREE.Float32BufferAttribute(phases, 1));
  const points = new THREE.BufferGeometry().setFromPoints(nodes);
  return { lines, points };
}

function NeuralLattice({ accent, accent2, amp, speed }: { accent: string; accent2: string; amp: number; speed: number }) {
  const group = useRef<THREE.Group>(null);
  const { lines, points } = useMemo(() => buildLattice(110, 1.75), []);
  const material = useMemo(
    () => new THREE.ShaderMaterial({
      vertexShader: latticeVert,
      fragmentShader: latticeFrag,
      uniforms: { uTime: { value: 0 }, uAmp: { value: 0 }, uA: { value: new THREE.Color(accent) }, uB: { value: new THREE.Color(accent2) } },
      transparent: true,
      depthWrite: false,
      blending: THREE.AdditiveBlending,
    }),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [],
  );
  useEffect(() => {
    (material.uniforms.uA.value as THREE.Color).set(accent);
    (material.uniforms.uB.value as THREE.Color).set(accent2);
  }, [accent, accent2, material]);
  useFrame((state, delta) => {
    material.uniforms.uTime.value = state.clock.elapsedTime;
    material.uniforms.uAmp.value = THREE.MathUtils.damp(material.uniforms.uAmp.value as number, amp, 6, delta);
    if (group.current) group.current.rotation.y -= delta * 0.08 * speed;
  });
  return (
    <group ref={group} position={[0, 0.15, 0]}>
      <lineSegments geometry={lines} material={material} />
      <points geometry={points}>
        <pointsMaterial color={accent} size={0.045} transparent opacity={0.9} blending={THREE.AdditiveBlending} depthWrite={false} />
      </points>
    </group>
  );
}

/* ------------------------------------------------------------ الحلقات */

/** حلقة مقطّعة بأقواس، تدور حول محور مائل. */
function SegmentRing({ radius, width, segments, gap, color, speed, tilt, opacity = 0.85 }: {
  radius: number; width: number; segments: number; gap: number; color: string; speed: number; tilt: [number, number, number]; opacity?: number;
}) {
  const ref = useRef<THREE.Group>(null);
  const arcs = useMemo(() => {
    const step = (Math.PI * 2) / segments;
    return Array.from({ length: segments }, (_, i) => new THREE.RingGeometry(radius - width, radius, 48, 1, i * step, step * (1 - gap)));
  }, [gap, radius, segments, width]);
  useFrame((_, delta) => {
    if (ref.current) ref.current.rotation.z += delta * speed;
  });
  return (
    <group rotation={tilt}>
      <group ref={ref}>
        {arcs.map((g, i) => (
          <mesh key={i} geometry={g}>
            <meshBasicMaterial color={color} transparent opacity={i % 3 === 0 ? opacity : opacity * 0.45} side={THREE.DoubleSide} blending={THREE.AdditiveBlending} depthWrite={false} />
          </mesh>
        ))}
      </group>
    </group>
  );
}

/** حلقة تدريج دقيقة (علامات قياس). */
function TickRing({ radius, count, color, speed, tilt }: { radius: number; count: number; color: string; speed: number; tilt: [number, number, number] }) {
  const ref = useRef<THREE.Group>(null);
  const geometry = useMemo(() => {
    const pts: number[] = [];
    for (let i = 0; i < count; i += 1) {
      const a = (i / count) * Math.PI * 2;
      const len = i % 10 === 0 ? 0.14 : i % 5 === 0 ? 0.08 : 0.04;
      pts.push(Math.cos(a) * radius, Math.sin(a) * radius, 0, Math.cos(a) * (radius + len), Math.sin(a) * (radius + len), 0);
    }
    const g = new THREE.BufferGeometry();
    g.setAttribute('position', new THREE.Float32BufferAttribute(pts, 3));
    return g;
  }, [count, radius]);
  useFrame((_, delta) => {
    if (ref.current) ref.current.rotation.z += delta * speed;
  });
  return (
    <group rotation={tilt}>
      <group ref={ref}>
        <lineSegments geometry={geometry}>
          <lineBasicMaterial color={color} transparent opacity={0.7} blending={THREE.AdditiveBlending} />
        </lineSegments>
      </group>
    </group>
  );
}

/* ------------------------------------------------------------ منصة الإسقاط */

const beamFrag = `
uniform float uTime; uniform vec3 uA; uniform float uAmp; varying vec2 vUv;
void main() {
  float fade = pow(1.0 - vUv.y, 1.6);
  float stripes = 0.6 + 0.4 * sin(vUv.x * 80.0 + uTime * 3.0);
  gl_FragColor = vec4(uA, fade * 0.22 * stripes * (0.7 + uAmp));
}`;

function Platform({ accent, accent2, amp, speed }: { accent: string; accent2: string; amp: number; speed: number }) {
  const beam = useMemo(
    () => new THREE.ShaderMaterial({
      vertexShader: 'varying vec2 vUv; void main(){ vUv = uv; gl_Position = projectionMatrix * modelViewMatrix * vec4(position,1.0); }',
      fragmentShader: beamFrag,
      uniforms: { uTime: { value: 0 }, uA: { value: new THREE.Color(accent) }, uAmp: { value: 0 } },
      transparent: true,
      depthWrite: false,
      side: THREE.DoubleSide,
      blending: THREE.AdditiveBlending,
    }),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [],
  );
  useEffect(() => { (beam.uniforms.uA.value as THREE.Color).set(accent); }, [accent, beam]);
  const pulse = useRef<THREE.Mesh>(null);
  useFrame((state, delta) => {
    beam.uniforms.uTime.value = state.clock.elapsedTime;
    beam.uniforms.uAmp.value = THREE.MathUtils.damp(beam.uniforms.uAmp.value as number, amp, 5, delta);
    if (pulse.current) {
      const t = (state.clock.elapsedTime * 0.5 * speed) % 1;
      pulse.current.scale.setScalar(0.4 + t * 1.6);
      (pulse.current.material as THREE.MeshBasicMaterial).opacity = (1 - t) * 0.7;
    }
  });
  return (
    <group position={[0, -1.55, 0]}>
      <mesh rotation={[-Math.PI / 2, 0, 0]}>
        <ringGeometry args={[1.25, 1.3, 96]} />
        <meshBasicMaterial color={accent} transparent opacity={0.9} blending={THREE.AdditiveBlending} />
      </mesh>
      <mesh rotation={[-Math.PI / 2, 0, 0]}>
        <ringGeometry args={[0.8, 0.83, 96]} />
        <meshBasicMaterial color={accent2} transparent opacity={0.7} blending={THREE.AdditiveBlending} />
      </mesh>
      <mesh rotation={[-Math.PI / 2, 0, 0]}>
        <circleGeometry args={[1.25, 96]} />
        <meshBasicMaterial color={accent} transparent opacity={0.07} blending={THREE.AdditiveBlending} />
      </mesh>
      <mesh ref={pulse} rotation={[-Math.PI / 2, 0, 0]}>
        <ringGeometry args={[0.95, 1.0, 96]} />
        <meshBasicMaterial color={accent} transparent opacity={0.5} blending={THREE.AdditiveBlending} />
      </mesh>
      <SegmentRing radius={1.55} width={0.05} segments={24} gap={0.35} color={accent} speed={0.15 * speed} tilt={[-Math.PI / 2, 0, 0]} opacity={0.6} />
      <mesh position={[0, 1.35, 0]} material={beam}>
        <cylinderGeometry args={[0.9, 1.25, 2.7, 64, 1, true]} />
      </mesh>
    </group>
  );
}

/** جسيمات بيانات تصعد من المنصة. */
function DataMotes({ count, color, speed }: { count: number; color: string; speed: number }) {
  const ref = useRef<THREE.Points>(null);
  const positions = useMemo(() => {
    const arr = new Float32Array(count * 3);
    for (let i = 0; i < count; i += 1) {
      const r = 0.3 + Math.random() * 1.0;
      const a = Math.random() * Math.PI * 2;
      arr[i * 3] = Math.cos(a) * r;
      arr[i * 3 + 1] = -1.5 + Math.random() * 3.2;
      arr[i * 3 + 2] = Math.sin(a) * r;
    }
    return arr;
  }, [count]);
  useFrame((_, delta) => {
    const geo = ref.current?.geometry;
    if (!geo) return;
    const pos = geo.attributes.position as THREE.BufferAttribute;
    for (let i = 0; i < count; i += 1) {
      let y = pos.getY(i) + delta * (0.25 + (i % 5) * 0.06) * speed;
      if (y > 1.8) y = -1.5;
      pos.setY(i, y);
    }
    pos.needsUpdate = true;
  });
  return (
    <points ref={ref}>
      <bufferGeometry>
        <bufferAttribute attach="attributes-position" args={[positions, 3]} />
      </bufferGeometry>
      <pointsMaterial color={color} size={0.03} transparent opacity={0.8} depthWrite={false} blending={THREE.AdditiveBlending} />
    </points>
  );
}

/* ------------------------------------------------------------ شخصية مخصصة */

function disposeMaterial(material: THREE.Material) {
  for (const value of Object.values(material)) if (value instanceof THREE.Texture) value.dispose();
  material.dispose();
}

/** يحمّل ملف ‎.glb‎ ويكسوه بمادة نترون الهولوغرافية ويضبط حجمه ليقف على المنصة. */
function Character({ url, accent, accent2, amp, speed, onError }: { url: string; accent: string; accent2: string; amp: number; speed: number; onError: () => void }) {
  const [scene, setScene] = useState<THREE.Object3D | null>(null);
  const holo = useHoloMaterial(accent, accent2, 1);
  const group = useRef<THREE.Group>(null);
  const failed = useRef(onError);
  failed.current = onError;
  useEffect(() => {
    let alive = true;
    let loaded: THREE.Object3D | undefined;
    new GLTFLoader().load(url, (gltf) => {
      if (!alive) return;
      const root = gltf.scene;
      loaded = root;
      const box = new THREE.Box3().setFromObject(root);
      const size = box.getSize(new THREE.Vector3());
      const scale = 3.0 / Math.max(size.y, 0.001);
      root.scale.setScalar(scale);
      const center = box.getCenter(new THREE.Vector3()).multiplyScalar(scale);
      root.position.set(-center.x, -1.55 - box.min.y * scale, -center.z);
      root.traverse((obj) => {
        const mesh = obj as THREE.Mesh;
        if (!mesh.isMesh) return;
        // مواد الملف وصوره لا تُستخدم: تُحرَّر من ذاكرة الرسوميات فوراً
        [mesh.material].flat().forEach(disposeMaterial);
        mesh.material = holo;
      });
      setScene(root);
    }, undefined, () => { if (alive) failed.current(); });
    return () => {
      alive = false;
      loaded?.traverse((obj) => (obj as THREE.Mesh).geometry?.dispose());
    };
  }, [holo, url]);
  useFrame((state, delta) => {
    holo.uniforms.uTime.value = state.clock.elapsedTime;
    holo.uniforms.uAmp.value = THREE.MathUtils.damp(holo.uniforms.uAmp.value as number, amp, 6, delta);
    if (group.current) group.current.rotation.y = Math.sin(state.clock.elapsedTime * 0.3 * speed) * 0.35;
  });
  return scene ? <group ref={group}><primitive object={scene} /></group> : null;
}

/* ------------------------------------------------------------ المشهد */

const FRAME_MS = 1000 / 30;

/** يطلب 30 إطاراً في الثانية على الأكثر (كانت سرعة الشاشة، حتى 144)؛ بلا طلب لا يُرسم شيء. */
function Ticker() {
  const invalidate = useThree((state) => state.invalidate);
  useEffect(() => {
    let frame = 0;
    let last = 0;
    const tick = (now: number) => {
      frame = requestAnimationFrame(tick);
      if (now - last < FRAME_MS - 2) return;
      last = now;
      invalidate();
    };
    frame = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(frame);
  }, [invalidate]);
  return null;
}

/** تفضيل النظام «تقليل الحركة». */
function usePrefersStill(): boolean {
  const [still, setStill] = useState(() => matchMedia('(prefers-reduced-motion: reduce)').matches);
  useEffect(() => {
    const query = matchMedia('(prefers-reduced-motion: reduce)');
    const update = () => setStill(query.matches);
    query.addEventListener('change', update);
    return () => query.removeEventListener('change', update);
  }, []);
  return still;
}

function Scene(props: SentinelProps) {
  const speed = props.reducedMotion ? 0.15 : 1;
  const { accent, accent2, amp } = props;
  const busy = props.mode === 'thinking' ? 2.2 : props.mode === 'listening' ? 1.5 : 1;
  return (
    <>
      {props.characterUrl ? (
        <Character url={props.characterUrl} accent={accent} accent2={accent2} amp={amp} speed={speed} onError={props.onCharacterError ?? (() => undefined)} />
      ) : (
        <>
          <Crystal accent={accent} accent2={accent2} amp={amp} mode={props.mode} speed={speed} />
          <NeuralLattice accent={accent} accent2={accent2} amp={amp} speed={speed} />
        </>
      )}
      <SegmentRing radius={2.15} width={0.035} segments={36} gap={0.25} color={accent} speed={0.25 * speed * busy} tilt={[Math.PI / 2.35, 0, 0]} />
      <SegmentRing radius={2.45} width={0.02} segments={8} gap={0.55} color={accent2} speed={-0.4 * speed * busy} tilt={[Math.PI / 2.1, 0.25, 0]} />
      <TickRing radius={2.7} count={120} color={accent} speed={0.05 * speed} tilt={[Math.PI / 2.2, 0, 0]} />
      <SegmentRing radius={2.0} width={0.015} segments={3} gap={0.6} color={accent} speed={0.9 * speed * busy} tilt={[0.2, 0.9, 0]} opacity={0.5} />
      <Platform accent={accent} accent2={accent2} amp={amp} speed={speed} />
      {props.particles ? <DataMotes count={260} color={accent} speed={speed} /> : null}
      {props.bloom > 0.05 ? (
        <EffectComposer multisampling={0}>
          <Bloom luminanceThreshold={0.3} mipmapBlur intensity={props.bloom * 0.6} radius={0.6} />
        </EffectComposer>
      ) : null}
    </>
  );
}

/** بديل ثنائي الأبعاد عند تعذر WebGL. */
class Fallback extends Component<{ children: ReactNode }, { failed: boolean }> {
  override state = { failed: false };
  static getDerivedStateFromError(): { failed: boolean } {
    return { failed: true };
  }
  override render() {
    return this.state.failed ? <Orb /> : this.props.children;
  }
}

const Orb = () => <div className="css-core"><div className="orb" /></div>;

export function Sentinel(props: SentinelProps) {
  const still = usePrefersStill() || props.reducedMotion;
  if (!has3d()) return <div className="reactor"><Orb /></div>;
  return (
    <div className="reactor">
      <Fallback>
        <Canvas
          camera={{ position: [0, 0.9, 6.6], fov: 40 }}
          frameloop="demand"
          dpr={[1, 1.75]}
          gl={{ alpha: true, antialias: true, premultipliedAlpha: false }}
          onCreated={({ gl, camera }) => {
            gl.setClearColor(0x000000, 0);
            camera.lookAt(0, -0.1, 0);
          }}
        >
          <Suspense fallback={null}>
            {props.visible && !still ? <Ticker /> : null}
            <Scene {...props} reducedMotion={still} />
          </Suspense>
        </Canvas>
      </Fallback>
    </div>
  );
}
