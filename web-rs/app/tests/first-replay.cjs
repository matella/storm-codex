// Run against the release app with the committed replay fixtures imported.
// Usage: node first-replay.cjs ORIGIN
const assert = require('node:assert/strict');
const { chromium } = require('playwright');
const [origin] = process.argv.slice(2);
assert.ok(origin, 'Usage: node first-replay.cjs ORIGIN');

(async () => {
  const browser = await chromium.launch({
    args: ['--no-sandbox'],
    ...(process.env.CHROMIUM_PATH ? { executablePath: process.env.CHROMIUM_PATH } : {}),
  });
  try {
    const page = await browser.newPage({ viewport: { width: 1250, height: 900 } });
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    page.setDefaultTimeout(12000);
    await page.addInitScript(() => {
      localStorage.setItem('onboarding_done', '1');
      localStorage.setItem('whatsnew_seen', '9999-01-01');
      sessionStorage.setItem('standalone_welcome_decided', '1');
      Object.defineProperty(navigator, 'clipboard', { value: {
        writeText: async value => { window.copied = value; },
      } });
    });

    const replays = await (await page.request.get(origin + '/api/matches?limit=10')).json();
    let id;
    for (const match of replays) {
      const insights = await (await page.request.get(origin + `/api/matches/${match.id}/insights`)).json();
      if (insights.fights?.length > 1) { id = match.id; break; }
    }
    assert.ok(id, 'Import a public replay with at least two fights');

    let indexed = false;
    let phase = 'importing';
    await page.route('**/api/standalone/status', route => route.fulfill({ json: {
      phase, done: indexed ? 1 : 0, total: phase === 'ready' ? 0 : 5, dataDir: 'C:\\Storm Codex',
    } }));
    const newest = url => url.pathname === '/api/matches' && url.search === '?limit=1';
    await page.route(newest, route => route.fulfill({ json: indexed ? replays.filter(r => r.id === id) : [] }));
    await page.goto(origin + '/v2/welcome');
    const review = page.getByRole('link', { name: 'Review your first match' });
    await page.getByRole('link', { name: 'Explore a sample replay' }).waitFor();
    assert.equal(await review.count(), 0);
    indexed = true;
    await review.waitFor();
    assert.match(await page.locator('.wpct').textContent(), /1 of 5 replays/);
    await review.click();
    await page.waitForURL(origin + `/v2/match/${id}?moment=0`);

    const slider = page.getByRole('slider', { name: 'replay time' });
    await slider.waitFor();
    const next = page.getByRole('button', { name: 'Next event', exact: true });
    const previous = page.getByRole('button', { name: 'Previous event', exact: true });
    assert.equal(await previous.isDisabled(), true);
    await next.click();
    const first = Number(await slider.inputValue());
    assert.ok(first > 0);
    await next.click();
    assert.ok(Number(await slider.inputValue()) > first);
    await previous.click();
    assert.ok(Math.abs(Number(await slider.inputValue()) - first) < 0.11);
    await page.getByRole('button', { name: 'Copy link to this moment' }).click();
    const url = await page.evaluate(() => window.copied);
    assert.match(url, new RegExp(`/v2/match/${id}\\?moment=`));
    assert.ok(Math.abs(Number(new URL(url).searchParams.get('moment')) - first) < 0.11);

    await page.goto(origin + '/v2/matches?mode=50101');
    await page.locator('a.ds-mrow').first().click();
    const archive = page.getByRole('link', { name: 'Back to archive' });
    assert.equal(await archive.getAttribute('href'), '/v2/matches?mode=50101');
    await archive.click();
    await page.waitForURL(origin + '/v2/matches?mode=50101');
    indexed = false;
    phase = 'ready';
    await page.goto(origin + '/v2/setup?step=ready');
    await page.getByRole('link', { name: 'Choose a replay folder' }).click();
    await page.waitForURL('**/v2/setup?step=folders');
    await page.getByRole('button', { name: 'Add folder', exact: true }).waitFor();
    await page.goto(origin + '/v2/setup?step=ready');
    await page.getByRole('button', { name: 'Open Storm Codex' }).click();
    await page.waitForURL('**/v2/welcome');
    await page.getByRole('button', { name: 'Add folder', exact: true }).waitFor();
    assert.equal(await review.count(), 0);
    assert.deepEqual(errors, []);
    console.log('First replay during import, fight navigation, timestamp clipboard, filtered archive, and empty-folder recovery passed.');
  } finally {
    await browser.close();
  }
})().catch(error => {
  console.error(error);
  process.exitCode = 1;
});
