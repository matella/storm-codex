// Run against a local server with the app bundles, public replay fixtures, and one scouting report.
// Usage: node nexus.cjs ORIGIN [SCREENSHOT_DIR]
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require('playwright');

const [origin, evidence] = process.argv.slice(2);
assert.ok(origin, 'Usage: node nexus.cjs ORIGIN [SCREENSHOT_DIR]');

async function screenshot(page, name) {
  if (evidence) await page.screenshot({ path: path.join(evidence, name) });
}

async function json(page, url) {
  const response = await page.request.get(origin + url);
  assert.ok(response.ok(), url);
  return response.json();
}

(async () => {
  const browser = await chromium.launch({
    args: ['--no-sandbox'],
    ...(process.env.CHROMIUM_PATH ? { executablePath: process.env.CHROMIUM_PATH } : {}),
  });
  try {
    const errors = [];
    const desktop = await browser.newPage({ viewport: { width: 1366, height: 900 } });
    desktop.on('pageerror', error => errors.push(error.message));
    desktop.setDefaultTimeout(15000);

    const french = await browser.newPage();
    await french.goto(origin + '/v2/?lang=fr');
    await french.waitForURL(origin + '/v2/setup?lang=fr');
    await french.reload();
    await french.getByRole('heading', { name: 'Premier lancement' }).waitFor();
    await french.goto(origin + '/v2/?s=1&lang=fr');
    await french.locator('.nexus-session').waitFor();
    assert.equal(new URL(french.url()).searchParams.get('s'), '1');
    await french.close();
    await desktop.goto(origin + '/');
    await desktop.waitForURL('**/setup');
    await desktop.getByRole('button', { name: 'English', exact: true }).waitFor();
    assert.equal(await desktop.locator('.nexus-setup-steps li').count(), 2);
    await desktop.getByRole('button', { name: 'Français', exact: true }).click();
    await desktop.getByRole('heading', { name: 'Premier lancement' }).waitFor();
    assert.match(await desktop.locator('html').getAttribute('lang'), /^fr/);
    await screenshot(desktop, 'setup-fr.png');
    await desktop.getByRole('link', { name: 'Continuer', exact: true }).click();
    await desktop.getByRole('heading', { name: 'Tout est prêt' }).waitFor();
    await desktop.getByRole('button', { name: 'Ouvrir Storm Codex' }).click();
    await desktop.waitForURL(origin + '/');
    await desktop.locator('.nexus-session .nexus-key-moment').waitFor();
    assert.equal(await desktop.evaluate(() => localStorage.getItem('setup_done')), '1');
    await screenshot(desktop, 'session.png');

    const moment = desktop.locator('.nexus-session .nexus-key-moment a');
    const url = new URL(await moment.getAttribute('href'), origin);
    const timestamp = Number(url.searchParams.get('moment'));
    await moment.click();
    const clock = desktop.getByRole('slider', { name: 'replay time' });
    await clock.waitFor();
    assert.ok(Math.abs(Number(await clock.inputValue()) - timestamp) < 0.11);
    await screenshot(desktop, 'replay.png');
    await desktop.getByRole('link', { name: 'Préparer en régie' }).click();
    const review = desktop.locator('.nexus-cast-review');
    await review.waitFor();
    assert.equal(await review.locator('a').getAttribute('href'), url.pathname + url.search);
    await screenshot(desktop, 'cast.png');

    const reports = await json(desktop, '/api/scouting');
    assert.ok(reports.length, 'Create one scouting report in the fixture database');
    const reportPath = '/scouting/' + reports[0].id;
    const routes = [
      ['/live', 'play'], ['/matches', 'replays'], [url.pathname, 'replays'],
      ['/players', 'research'], ['/chat', 'research'], ['/maps', 'research'],
      ['/heroes', 'research'], ['/patches', 'research'], ['/hero-changes', 'research'],
      ['/records', 'research'], ['/compare', 'research'], ['/trends', 'research'],
      ['/synergies', 'research'], ['/leagues', 'research'], ['/scouting', 'production'],
      [reportPath, 'production'], ['/cast', 'production'], ['/overlay-builder', 'production'],
      ['/admin', 'settings'],
    ];
    for (const [route, family] of routes) {
      await desktop.goto(origin + route);
      await desktop.locator('#main[data-nexus-view="' + family + '"]').waitFor();
      await desktop.locator('#main .ds-loading').first().waitFor({ state: 'hidden' });
      assert.equal(await desktop.locator('.nexus-rail').isVisible(), true, route);
    }

    await desktop.goto(origin + url.pathname);
    const imageButton = desktop.getByRole('button', { name: 'Enregistrer en image' });
    await imageButton.waitFor();
    const pngDownload = desktop.waitForEvent('download');
    await imageButton.click();
    const png = await pngDownload;
    const bytes = fs.readFileSync(await png.path());
    assert.equal(bytes.subarray(0, 8).toString('hex'), '89504e470d0a1a0a');
    assert.equal(bytes.readUInt32BE(16), 1200);
    assert.equal(bytes.readUInt32BE(20), 675);
    if (evidence) await png.saveAs(path.join(evidence, 'match-card.png'));

    await desktop.goto(origin + reportPath);
    const htmlDownload = desktop.waitForEvent('download');
    await desktop.getByRole('button', { name: 'Exporter en HTML' }).click();
    const htmlReport = await htmlDownload;
    const file = await htmlReport.path();
    const html = fs.readFileSync(file, 'utf8');
    assert.match(html, /<html lang="fr-FR">/);
    assert.match(html, /Dossier de repérage/);
    const offline = await browser.newPage();
    const remoteRequests = [];
    offline.on('request', request => {
      if (/^https?:/.test(request.url())) remoteRequests.push(request.url());
    });
    await offline.setContent(html, { waitUntil: 'load' });
    await offline.locator('.brand .activity-mark').waitFor();
    assert.deepEqual(remoteRequests, []);
    await screenshot(offline, 'scouting-offline-fr.png');

    const mobile = await browser.newPage({ viewport: { width: 390, height: 850 }, reducedMotion: 'reduce' });
    mobile.on('pageerror', error => errors.push(error.message));
    await mobile.goto(origin + '/v2/matches');
    const menu = mobile.getByRole('button', { name: 'Menu', exact: true });
    await menu.waitFor();
    assert.equal(await mobile.locator('.nexus-rail').isVisible(), false);
    await menu.click();
    await mobile.locator('.nexus-rail').waitFor();
    await mobile.keyboard.press('Escape');
    assert.equal(await menu.evaluate(el => el === document.activeElement), true);
    await menu.click();
    await mobile.locator('.nexus-rail').getByRole('link', { name: 'First launch' }).click();
    await mobile.waitForURL('**/v2/setup');
    await mobile.getByRole('heading', { name: 'Language' }).waitFor();
    assert.equal(await mobile.locator('.nexus-setup-panel').evaluate(el => getComputedStyle(el).animationName), 'none');
    assert.equal(await mobile.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
    await screenshot(mobile, 'setup-mobile.png');

    const windowsFlow = await browser.newPage();
    windowsFlow.on('pageerror', error => errors.push(error.message));
    await windowsFlow.route('**/api/standalone/status', route =>
      route.fulfill({ json: { phase: 'importing', dataDir: 'C:\\Storm Codex', done: 4, total: 8 } }));
    await windowsFlow.goto(origin + '/setup');
    await windowsFlow.getByRole('heading', { name: 'Language' }).waitFor();
    for (const step of ['Replay folders', 'Accounts', 'Game data', 'Ready']) {
      await windowsFlow.getByRole('link', { name: 'Continue', exact: true }).click();
      await windowsFlow.getByRole('heading', { name: step, exact: true }).waitFor();
    }
    await windowsFlow.getByRole('button', { name: 'Open Storm Codex' }).click();
    await windowsFlow.waitForURL('**/welcome');
    await windowsFlow.getByRole('progressbar').waitFor();
    assert.deepEqual(errors, []);
    console.log('Setup, locale persistence, responsive /v2 navigation, replay seek, cast handoff, route coverage, PNG, and offline HTML passed.');
  } finally {
    await browser.close();
  }
})().catch(error => {
  console.error(error);
  process.exitCode = 1;
});
