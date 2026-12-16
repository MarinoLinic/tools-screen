const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {pathToFileURL} = require('node:url');
const playwright = require(process.env.SCREEN_TOOLS_PLAYWRIGHT || 'playwright');

(async () => {
  const report = path.resolve(process.argv[2]);
  const out = path.resolve(process.argv[3]);
  assert.ok(fs.existsSync(report), 'Pass a real generated index.html');
  fs.mkdirSync(out, {recursive: true});
  const browser = await playwright.chromium.launch({headless:true,
    executablePath:'C:\\Program Files\\BraveSoftware\\Brave-Browser\\Application\\brave.exe'});
  try {
    const record = process.env.SCREEN_TOOLS_QA_RECORD === '1';
    const context = await browser.newContext({viewport:{width:1080,height:760},
      ...(record ? {recordVideo:{dir:out,size:{width:1080,height:760}}} : {}),colorScheme:'dark'});
    const page = await context.newPage();
    const errors = [];
    page.on('pageerror', error => errors.push(String(error)));
    await page.goto(pathToFileURL(report).href);
    await page.locator('h1').waitFor();
    assert.ok((await page.locator('h1').innerText()).length > 0);
    assert.ok(await page.locator('a[href$=".md"]').count(), 'Evidence links exist');
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    if (await page.locator('video').count()) {
      await page.waitForFunction(() => document.querySelector('video').readyState >= 2);
      const media = await page.locator('video').evaluate(async video => {
        video.muted = true;
        await video.play();
        await new Promise(resolve => setTimeout(resolve,400));
        const result = {width:video.videoWidth,duration:video.duration,time:video.currentTime};
        video.pause();
        return result;
      });
      assert.ok(media.width > 0 && media.duration > 0 && media.time > 0, 'Real video plays');
    }
    await page.screenshot({path:path.join(out,'desktop.png'),fullPage:true});
    await page.waitForTimeout(1400);
    await page.evaluate(async () => {
      const distance = Math.max(0, document.documentElement.scrollHeight - innerHeight);
      for (let step=0; step<=24; step++) {
        scrollTo(0,distance*step/24);
        await new Promise(resolve => setTimeout(resolve,90));
      }
    });
    await page.waitForTimeout(1000);
    await page.evaluate(() => scrollTo({top:0,behavior:'smooth'}));
    await page.waitForTimeout(1600);
    const video = page.video();
    await context.close();
    const recorded = video ? await video.path() : null;
    const mobile = await browser.newContext({viewport:{width:390,height:844},colorScheme:'light'});
    const phone = await mobile.newPage();
    await phone.goto(pathToFileURL(report).href);
    assert.ok(await phone.evaluate(() => document.documentElement.scrollWidth <= innerWidth), 'No phone overflow');
    await phone.screenshot({path:path.join(out,'mobile.png'),fullPage:true});
    await mobile.close();
    assert.deepEqual(errors, []);
    console.log(JSON.stringify({video:recorded,desktop:path.join(out,'desktop.png'),mobile:path.join(out,'mobile.png'),pageErrors:errors}));
  } finally {
    await browser.close();
  }
})().catch(error => { console.error(error);process.exitCode=1; });
