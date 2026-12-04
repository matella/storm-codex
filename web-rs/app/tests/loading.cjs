// Requires a running development server with the app and sources bundles, and at least
// three imported public replay fixtures. Usage: node loading.cjs http://127.0.0.1:8088
const assert = require('node:assert/strict');
const { chromium } = require('playwright');

const [origin, evidence] = process.argv.slice(2);
assert.ok(origin, 'Usage: node loading.cjs ORIGIN [SCREENSHOT_DIR]');

function gate() {
  let release;
  const promise = new Promise(resolve => { release = resolve; });
  return { promise, release };
}

(async () => {
  const browser = await chromium.launch({
    args: ['--no-sandbox'],
    ...(process.env.CHROMIUM_PATH ? { executablePath: process.env.CHROMIUM_PATH } : {}),
  });
  try {
    const page = await browser.newPage({ viewport: { width: 1280, height: 850 } });
    page.setDefaultTimeout(15000);
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.addInitScript(() => {
      localStorage.setItem('onboarding_done', '1');
      localStorage.setItem('whatsnew_seen', '9999-01-01');
      sessionStorage.setItem('standalone_welcome_decided', '1');
    });

    const known = await page.request.get(origin + '/api/matches?limit=4');
    assert.ok(known.ok());
    const matches = await known.json();
    assert.ok(matches.length >= 3, 'Import at least three public replay fixtures');
    const matchId = matches[0].id;

    let socket;
    await page.routeWebSocket('**/ws', ws => { socket = ws; });
    let hold = gate();
    let forceFailure = false;
    await page.route(url => url.pathname === '/api/matches' && url.searchParams.has('offset'), async route => {
      const pending = hold;
      if (pending) await pending.promise;
      if (forceFailure) return route.fulfill({ status: 503, json: { error: 'fixture' } });
      const url = new URL(route.request().url());
      url.searchParams.set('limit', '2');
      const response = await route.fetch({ url: url.toString() });
      return route.fulfill({ response });
    });

    await page.goto(origin + '/matches');
    const archive = page.locator('.ds-loading .ds-skeleton-list');
    const rows = page.locator('a.ds-mrow');
    await archive.waitFor();
    assert.equal(await archive.locator('.ds-skeleton-row').count(), 4);
    assert.equal(await rows.count(), 0);
    if (evidence) await page.screenshot({ path: evidence + '/archive-loading.png' });
    hold.release();
    await rows.first().waitFor();
    await archive.waitFor({ state: 'hidden' });
    assert.equal(await rows.count(), 2);

    hold = gate();
    await page.getByRole('button', { name: 'Load more', exact: true }).click();
    await archive.waitFor();
    assert.equal(await rows.count(), 2);
    assert.equal(await archive.locator('.ds-skeleton-row').count(), 2);
    hold.release();
    await archive.waitFor({ state: 'hidden' });
    assert.equal(await rows.count(), matches.length);

    hold = gate();
    assert.ok(socket, 'Archive live channel connected');
    socket.send(JSON.stringify({ type: 'match.parsed', map: matches[0].map }));
    await page.getByText('Refreshing…', { exact: true }).waitFor();
    assert.equal(await rows.count(), matches.length);
    assert.equal(await archive.count(), 0);
    hold.release();
    await page.getByText('Refreshing…', { exact: true }).waitFor({ state: 'hidden' });
    assert.equal(await rows.count(), 2);

    hold = undefined;
    forceFailure = true;
    await page.goto(origin + '/matches');
    await page.getByRole('button', { name: 'Retry', exact: true }).waitFor();
    assert.equal(await archive.count(), 0);
    forceFailure = false;
    await page.getByRole('button', { name: 'Retry', exact: true }).click();
    await rows.first().waitFor();

    await page.goto(origin + '/matches?map=does-not-exist');
    await page.getByText('No match for this filter.', { exact: true }).waitFor();
    assert.equal(await archive.count(), 0);

    await page.emulateMedia({ reducedMotion: 'reduce' });
    await page.setViewportSize({ width: 390, height: 850 });
    const replay = gate();
    await page.route(url => url.pathname === '/api/matches/' + matchId, async route => {
      await replay.promise;
      return route.continue();
    });
    await page.goto(origin + '/match/' + matchId + '?lang=fr');
    const placeholder = page.locator('.ds-skeleton-replay');
    await placeholder.waitFor();
    await page.getByText('Chargement de la fiche de match…', { exact: true }).waitFor();
    assert.match(await page.locator('html').getAttribute('lang'), /^fr/);
    assert.equal(await page.locator('.ds-loading .activity-mark i').first()
      .evaluate(el => getComputedStyle(el, '::before').animationName), 'none');
    if (evidence) await page.screenshot({ path: evidence + '/replay-loading-fr.png' });
    replay.release();
    await placeholder.waitFor({ state: 'hidden' });
    const replayTab = page.getByRole('button', { name: 'Replay 2D', exact: true });
    await replayTab.waitFor();
    const timeline = gate();
    await page.route(url => url.pathname === '/api/matches/' + matchId + '/replay2d', async route => {
      await timeline.promise;
      return route.continue();
    });
    await replayTab.click();
    await page.getByText('Chargement du replay…', { exact: true }).waitFor();
    await placeholder.waitFor();
    timeline.release();
    await placeholder.waitFor({ state: 'hidden' });
    await page.getByRole('slider', { name: 'replay time' }).waitFor();

    const olderSearch = gate();
    await page.route(url => url.pathname === '/api/players/search', async route => {
      const name = new URL(route.request().url()).searchParams.get('q');
      if (name === 'Alice') await olderSearch.promise;
      return route.fulfill({ json: { hits: [{ name, matched_name: name, toon: name, games: 2 }] } });
    });
    await page.goto(origin + '/compare');
    const picker = page.getByRole('textbox', { name: 'Player A' });
    await picker.fill('Alice');
    await Promise.all([page.waitForRequest(r => r.url().includes('q=Alice')), picker.press('Enter')]);
    await picker.fill('Bert');
    await picker.press('Enter');
    const bert = page.getByRole('button', { name: /Bert/ });
    await bert.waitFor();
    const aliceArrived = page.waitForResponse(r => r.url().includes('q=Alice'));
    olderSearch.release();
    await aliceArrived;
    await page.waitForLoadState('networkidle');
    assert.equal(await page.getByRole('button', { name: /Alice/ }).count(), 0);
    await bert.press('Enter');
    await page.waitForURL(url => url.searchParams.get('a') === 'Bert');

    await page.goto(origin + '/overlay/custom?scene=waiting');
    await page.locator('.activity-waiting .activity-mark').waitFor();
    assert.equal(await page.locator('.activity-waiting .activity-mark i').first()
      .evaluate(el => getComputedStyle(el, '::before').animationName), 'none');
    await page.goto(origin + '/widget');
    assert.equal(await page.locator('.activity-waiting').count(), 0);
    await page.goto(origin + '/draft/overlay');
    const team = page.locator('.draft-overlay .tl-head .teams .dot').first();
    const slot = page.locator('.draft-overlay .pk.active, .draft-overlay .bn.active').first();
    await team.waitFor();
    await slot.waitFor();
    assert.equal(await team.evaluate(el => getComputedStyle(el).animationName), 'none');
    assert.equal(await slot.evaluate(el => getComputedStyle(el, '::before').animationName), 'none');
    assert.deepEqual(errors, []);
    console.log('Archive first load, pagination, live refresh, retry and empty state passed.');
    console.log('French match skeleton, reduced motion and opt-in OBS waiting source passed.');
  } finally {
    await browser.close();
  }
})().catch(error => {
  console.error(error);
  process.exitCode = 1;
});
