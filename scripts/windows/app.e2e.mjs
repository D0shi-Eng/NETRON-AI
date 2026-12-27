// Drives the installed NETRON window. Started by e2e.ps1, which sets the E2E_* variables.
import { execFileSync, spawn } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { chromium } from 'playwright-core';

const { E2E_EXE, E2E_PROJECT, E2E_EVIDENCE } = process.env;
const MINUTE = 60_000;
const problems = [];
let app;
let page;

const ok = (message) => console.log(`ok  ${message}`);
function check(value, message) {
  if (!value) throw new Error(message);
  ok(message);
}
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
async function until(message, ms, test) {
  const start = Date.now();
  while (!(await test())) {
    if (Date.now() - start > ms) throw new Error(`${message} (waited ${ms / 1000} s)`);
    await sleep(500);
  }
  ok(`${message} (${((Date.now() - start) / 1000).toFixed(1)} s)`);
}
const shot = (name) => page.screenshot({ path: join(E2E_EVIDENCE, `${name}.png`) });

async function start() {
  app = spawn(E2E_EXE, [], { stdio: 'ignore' });
  let browser;
  await until('the app starts', MINUTE, async () => {
    browser = await chromium.connectOverCDP('http://127.0.0.1:9333').catch(() => null);
    page = browser?.contexts()[0]?.pages()[0];
    return Boolean(page);
  });
  page.on('pageerror', (err) => problems.push(`page error: ${err.message}`));
  page.on('console', (m) => m.type() === 'error' && problems.push(`console: ${m.text()}`));
  await page.locator('.tb-nav button').first().waitFor({ timeout: MINUTE });
  await page.setViewportSize({ width: 1440, height: 900 });
}
const open = (index) => page.locator('.tb-nav button').nth(index).click();
const button = (name) => page.getByRole('button', { name, exact: true });
const card = () => page.getByRole('alertdialog');

async function send(text) {
  const input = page.getByPlaceholder('Type a command').first();
  await input.fill(text);
  await button('Send').click();
}
const finished = () => button('Stop').count().then((n) => n === 0);

/** CPU seconds used so far by the app and its web view. */
const cpu = () => Number(execFileSync('powershell', ['-NoProfile', '-Command', "(Get-Process netron, msedgewebview2 -ErrorAction SilentlyContinue | Measure-Object CPU -Sum).Sum"]).toString().replace(',', '.'));

async function firstSession() {
  await start();
  const views = await page.locator('.tb-nav button').count();
  check(views === 13, 'all 13 pages are in the navigation');
  for (let i = 0; i < views; i += 1) {
    await open(i);
    await sleep(700);
    const text = await page.locator('main').innerText();
    if (text.trim().length < 20) problems.push(`page ${i} is empty`);
    await shot(`view-${String(i).padStart(2, '0')}`);
  }
  ok('every page opens');

  await open(1);
  await sleep(3000);
  const before = cpu();
  await sleep(10_000);
  const load = (cpu() - before) / 10;
  check(load < 0.8, `the idle window is light: ${(load * 100).toFixed(0)}% of one core`);

  await open(5);
  await page.locator('.sub-tabs button').nth(1).click();
  const llama = page.locator('.cli-card', { hasText: 'llama.cpp' });
  await until('the local server is found', MINUTE, async () => (await llama.locator('.tag.ok').count()) > 0);
  await llama.locator('.use-btn').click();
  await until('the model answers the check', 3 * MINUTE, async () => (await llama.locator('.probe.ok').count()) > 0);
  await shot('model-selected');

  await open(1);
  // Forward slashes: small models often drop the backslashes of a path when they write JSON.
  const target = join(E2E_PROJECT, 'hello.txt').replaceAll('\\', '/');
  await send(`Use the write_file tool to create the file ${target} with exactly this content: NETRON works`);
  await until('writing a file asks first', 12 * MINUTE, async () => (await card().count()) > 0);
  const asked = await card().locator('pre').innerText();
  console.log(`info the card says: ${JSON.stringify(asked)}`);
  check(asked.includes('hello.txt') && asked.includes('NETRON works'), 'the card shows the path and the full content');
  check(!existsSync(target), 'nothing is written before the answer');
  await shot('approval');
  await card().getByRole('button', { name: 'Allow' }).click();
  await until('the file is written after Allow', MINUTE, () => existsSync(target));
  check(readFileSync(target, 'utf8').trim() === 'NETRON works', 'the content is exactly what was asked for');
  await until('the turn ends', 12 * MINUTE, finished);
  await shot('task-done');

  const denied = join(E2E_PROJECT, 'denied.txt').replaceAll('\\', '/');
  await send(`Use the write_file tool to create the file ${denied} with this content: no`);
  await until('the second write asks too', 12 * MINUTE, async () => (await card().count()) > 0);
  await card().getByRole('button', { name: 'Deny' }).click();
  await sleep(3000);
  if (!(await finished())) await button('Stop').click();
  await until('Stop ends the turn', MINUTE, finished);
  check(!existsSync(denied), 'a denied write does not happen');

  await send('Write a very long story of two thousand words about the sea.');
  await sleep(4000);
  check(!(await finished()), 'a long answer is running');
  await button('Stop').click();
  await until('a running answer stops at once', 15_000, finished);
  await shot('stopped');

  check(app.exitCode === null, 'the app is still running');
}

async function afterRestart() {
  app.kill();
  await sleep(3000);
  await start();
  await open(1);
  await until('the conversation is there after a restart', 20_000, async () => (await page.locator('.chat-page').innerText()).includes('hello.txt') || (await page.getByText('hello.txt').count()) > 0 || (await page.getByText('write_file').count()) > 0);
  await open(5);
  check((await page.locator('.active-model').innerText()).includes('llama.cpp'), 'the chosen model is remembered');
  await shot('after-restart');
}

try {
  await firstSession();
  await afterRestart();
  check(problems.length === 0, `no page errors ${problems.join(' | ')}`);
} catch (err) {
  console.error(`FAILED: ${err.message}`);
  console.error(problems.join('\n'));
  await shot('failure').catch(() => {});
  console.error((await page?.locator('body').innerText().catch(() => ''))?.slice(0, 3000));
  process.exitCode = 1;
}
app?.kill();
process.exit();
