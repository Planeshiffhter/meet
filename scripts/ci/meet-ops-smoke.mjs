// End-to-end smoke against the production export and a real, isolated Axum/SQLite process.
// Requires Playwright and a local Chromium. No desktop profile or production credential is used.
import {mkdtemp,readFile,rm} from 'node:fs/promises';
import {spawn,execFileSync} from 'node:child_process';
import {createServer} from 'node:http';
import {randomBytes} from 'node:crypto';
import {join,resolve,sep} from 'node:path';
import {tmpdir} from 'node:os';
import {once} from 'node:events';
import {createRequire} from 'node:module';
import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';

const {chromium}=createRequire(import.meta.url)('playwright');
const directory=await mkdtemp(join(tmpdir(),'meet-ops-'));
const root=resolve(process.env.MEET_EXPORT || 'frontend/out');
const binary=resolve(process.env.CARGO_TARGET_DIR || 'target','debug/meet-ops-server');
const env={PATH:process.env.PATH,MEET_OPS_DB:join(directory,'smoke.sqlite'),MEET_SIGNING_SECRET:randomBytes(32).toString('hex')};
const web=createServer(async (req,res)=>{
  try {
    const route=new URL(req.url,'http://127.0.0.1').pathname;
    const name=resolve(root,'.'+(route==='/meet-ops'?'/meet-ops.html':route));
    if(!name.startsWith(root+sep))throw Error('invalid path');
    const content=await readFile(name);
    res.setHeader('Content-Type',({html:'text/html',js:'text/javascript',css:'text/css',woff2:'font/woff2'})[name.split('.').pop()] || 'application/octet-stream');
    res.end(content);
  }catch{res.writeHead(404);res.end();}
});
let server,browser;
try{
  const key=execFileSync(binary,['issue','smoke','editor','editor'],{env,encoding:'utf8',stdio:['ignore','pipe','pipe']}).trim();
  server=spawn(binary,[],{env,stdio:'inherit'});
  web.listen(3118,'127.0.0.1');
  await once(web,'listening');
  for(let n=0;n<40;n++){
    if(server.exitCode!==null)throw Error('Operations process exited before readiness');
    try{
      const r=await fetch('http://127.0.0.1:3100/api/v2/meet/pipelines',{headers:{'x-api-key':key}});
      assert.equal(r.status,200);break;
    }catch(e){if(n===39)throw e;await delay(100);}
  }
  browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM_PATH});
  const page=await browser.newPage();
  page.setDefaultTimeout(15000);
  const errors=[];
  page.on('pageerror',err=>errors.push(err.message));
  await page.goto('http://127.0.0.1:3118/meet-ops');
  const field=page.getByLabel('Credential',{exact:true});
  const click=name=>page.getByRole('button',{name,exact:true}).click();
  await field.fill('invalid');
  await click('Refresh list');
  await page.getByText(/HTTP 401/).waitFor();
  await field.fill(key);
  await click('Refresh list');
  await page.getByText('No records in this workspace.').waitFor();
  await click('Watch events');
  await click('Create record');
  await page.locator('article pre').filter({hasText:'Local transcript'}).waitFor();
  await page.locator('pre').filter({hasText:'com.sonora.meet.pipeline.v1'}).waitFor();
  await click('Update v1');
  await page.getByRole('button',{name:'Update v2'}).waitFor();
  await click('Stop events');
  await page.reload();
  await field.fill(key);
  await click('Refresh list');
  await page.getByRole('button',{name:'Update v2'}).waitFor();
  page.once('dialog',dialog=>dialog.accept());
  await click('Delete');
  await page.getByText('No records in this workspace.').waitFor();
  await click('Clear session');
  assert.equal(await field.inputValue(),'');
  assert.deepEqual(errors,[]);
  console.log('PASS: HTTP denial, empty state, create, live SSE, update, reload, delete, session clearing');
}finally{
  if(browser)await browser.close();
  if(web.listening)web.close();
  if(server && server.exitCode===null){server.kill();await once(server,'exit');}
  await rm(directory,{recursive:true,force:true});
}
