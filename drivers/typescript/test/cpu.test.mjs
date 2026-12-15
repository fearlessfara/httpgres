import assert from "node:assert/strict";
import test from "node:test";
import { httpgres } from "../dist/index.js";
const uri = "postgres://user@localhost/db";
const result = {fields:[{name:"n",dataTypeID:23}],rows:[["7"]],rowAsArray:true};
const respond = value => new Response(JSON.stringify(value), {headers:{"server-timing":"db;dur=2"}});
test("UTF-8 payload and complete diagnostics", async () => {
  let diag;
  const raw = {fields:[{name:"__proto__",dataTypeID:25}],rows:[["漢"]]};
  const sql = httpgres(uri,{fetch:async()=>respond(raw),onDiagnostics:d=>diag=d});
  const [row] = await sql.query("SELECT 1");
  assert.equal(row.__proto__, "漢");
  assert.equal(Object.getPrototypeOf(row), Object.prototype);
  assert.equal(diag.responseBytes,Buffer.byteLength(JSON.stringify(raw)));
  assert.equal(diag.serverTimingEntries[0].durMs,2);
  assert.ok(Math.abs(diag.clientDurationMs-diag.headersMs-diag.downloadMs-diag.decodeMs)<1e-6);
});
test("atomic batches preserve per-query modes without a diagnostic hook", async () => {
  const sql = httpgres(uri,{fetch:async url=>{
    assert.ok(url.endsWith('/sql'));
    return {ok:true,text:async()=>JSON.stringify({results:[result,result]})};
  }});
  const [a,b]=await sql.batch([sql.query("a"),sql.query("b",[],{arrayMode:true,fullResults:true})]);
  assert.deepEqual(a,[{n:7}]);
  assert.deepEqual(b.rows,[[7]]);
  assert.equal(b.rowAsArray,true);
});
test("read groups preserve ordering and isolate errors and callers",async()=>{
  const calls=[];
  const sql=httpgres(uri,{fetch:async (url,init)=>{
    assert.ok(url.endsWith("/sql/reads"));
    const {queries}=JSON.parse(init.body);
    calls.push(queries.map(q=>q.query));
    return respond({results:queries.map(q=>q.query==="bad"?{error:{message:"failed",code:"22012"}}:result)});
  }});
  const read=sql.readGroup({maxQueries:2});
  const pending=[read("a"),read("bad"),read("c"),sql.readGroup()("d")];
  const out=await Promise.allSettled(pending);
  assert.deepEqual(calls,[["a","bad"],["c"],["d"]]);
  assert.deepEqual(out[0].value,[{n:7}]);
  assert.equal(out[1].reason.code,"22012");
  assert.deepEqual(out[2].value,[{n:7}]);
  await assert.rejects(sql.readGroup({maxBytes:3})("a"),RangeError);
  const controller=new AbortController();
  const aborted=sql.readGroup({signal:controller.signal})("e");
  controller.abort();
  await assert.rejects(aborted,{name:"AbortError"});
  assert.equal(calls.length,3);
});
test("no fallback on an incompatible server",async()=>{
  let calls=0;
  const read=httpgres(uri,{fetch:async()=>{calls++;return respond({results:[]});}}).readGroup();
  const results=await Promise.allSettled([read("a"),read("b")]);
  assert.ok(results.every(r=>r.status==="rejected"));
  assert.equal(calls,1);
});

import { createPool, transaction } from "../dist/ws.js";

test("WebSocket pools keep proxy settings separate and connect lazily",async()=>{
  const first=createPool({connectionString:uri,endpoint:"wss://db.example.org"});
  const second=createPool({connectionString:uri,endpoint:"ws://localhost:9876/ws"});
  const a=new first.Client(uri), b=new second.Client(uri);
  assert.equal(first.totalCount,0);
  assert.equal(a.neonConfig.wsProxy(),"db.example.org/v2");
  assert.equal(b.neonConfig.wsProxy(),"localhost:9876/ws");
  assert.equal(a.neonConfig.useSecureWebSocket,true);
  assert.equal(b.neonConfig.useSecureWebSocket,false);
  assert.equal(a.neonConfig.pipelineConnect,false);
  assert.throws(()=>createPool({connectionString:uri,endpoint:"ws://db.example.org"}));
  await Promise.all([first.end(),second.end()]);
});

test("transactions never replay work and discard ambiguous sessions",async()=>{
  for(const fail of ["","BEGIN","work","COMMIT","ROLLBACK"]){
    const calls=[];
    const pool={connect:async()=>({
      query:async command=>{
        calls.push(command);
        if(command===fail) throw Error(command);
        return {command};
      },
      release:discard=>calls.push(discard),
    })};
    const run=transaction(pool,async()=>{
      calls.push("work");
      if(["work","ROLLBACK"].includes(fail)) throw Error("work");
      return 7;
    });
    if(fail) await assert.rejects(run);
    else assert.equal(await run,7);
    assert.equal(calls.at(-1),["BEGIN","COMMIT","ROLLBACK"].includes(fail));
    assert.equal(calls.filter(c=>c==="work").length,fail==="BEGIN"?0:1);
  }
});

test("size bounds use UTF-8 and do not replay multi-request reads", async () => {
  const bodies = [];
  const read = httpgres(uri, { fetch: async (_, init) => {
    bodies.push(init.body);
    return respond({results: [result]});
  }}).readGroup({maxBytes: 80});
  await Promise.all([read("SELECT $1",["東京"]), read("SELECT $1",["東京"])]);
  assert.equal(bodies.length, 2);
  assert.ok(bodies.every(body => Buffer.byteLength(body) <= 80));
});
