import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { byteRange } from "./worker.mjs";

const path = "/ASTRAL-1.2.2-Windows.zip";
const files = {[path]: { name: path.slice(1), key: "one", mime: "application/zip", version: "pinned", sha256: "a".repeat(64), size: 4 }};
const source = readFileSync(new URL("./worker.mjs", import.meta.url), "utf8").replace("/* RELEASES */ {}", JSON.stringify(files));
const {serve} = await import("data:text/javascript;base64," + Buffer.from(source).toString("base64"));
const call = (env, init = {}, p = path) => serve(new Request("https://example.org"+p, init), env);
const metadata = {size: 4, version:"pinned"};
const env = {
  ASSETS: {fetch: async () => new Response("static")},
  RELEASES: {
    head: async k => {assert.equal(k,"one");return metadata;},
    get: async (k,opt) => {
      assert.equal(k,"one");
      const r = opt.range;
      return {...metadata,range:r,body:new Response(r ? "abcd".slice(r.offset,r.offset+r.length) : "abcd").body};
    }
  }
};
test("Only registered paths reach R2",async()=>{
  for(const p of ["/","/releases/one","/astral-win64.zip","/constructor","/updates/stable.json","/../unknown"]){
    assert.equal(await (await call(env,{},p)).text(),"static");
  }
  assert.equal((await call(env,{method:"POST"})).status,405);
  assert.equal((await call(env,{method:"HEAD"})).headers.get("Content-Length"),"4");
  assert.equal(await (await call(env)).text(),"abcd");
  assert.equal((await call(env)).headers.get("x-astral-object-version"),null);
});
test("Content changes and missing buckets fail without returning substitute bytes",async()=>{
  for(const changed of [{size:3},{version:"replaced"}]){
    const resp=await call({RELEASES:{get:async()=>({...metadata,...changed,body:new Response("fail").body})}});
    assert.equal(resp.status,409);
    assert.equal(await resp.text(),"");
  }
  assert.equal((await call({})).status,503);
  assert.equal((await call({RELEASES:{get:async()=>null}})).status,503);
});
test("Partial transfers use a single validated range and matching If-Range",async()=>{
  for(const value of ["bytes=0-2,3-","bytes=9-11","bytes=3-1","bytes=-0","bytes=-","units=2-"]){
    assert.equal(byteRange(value,4),null);
    assert.equal((await call(env,{headers:{Range:value}})).status,416);
  }
  for(const [request,content] of [["bytes=1-","bcd"],["bytes=-1","d"],["bytes=1-2","bc"],["bytes=0-999","abcd"]]){
    const r=await call(env,{headers:{Range:request}});
    assert.equal(r.status,206);
    assert.equal(await r.text(),content);
  }
  assert.equal((await call(env,{headers:{Range:"bytes=2-","If-Range":"unknown"}})).status,200);
});
