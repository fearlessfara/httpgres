// Isolate SDK work. A fixed Fetch stub excludes sockets and Response stream setup.
import { httpgres } from '../../drivers/typescript/dist/index.js';
const fields = [23, 25, 16, 701, 25, 25, 23, 25].map((dataTypeID,i)=>({ name:'c'+i,dataTypeID }));
const headers = new Headers();
for(const size of [1, 40, 500]) {
  const rows = Array.from({length:size},(_,i)=>[String(i),'London','t','123.5','a'.repeat(128),'UK','42','sample']);
  const body = JSON.stringify({fields,rows,rowAsArray:true,command:'SELECT',rowCount:size});
  for (const arrayMode of [false,true]) {
    const sql = httpgres('postgres://test@localhost/db',{arrayMode,fetch:async()=>({ok:true,headers,text:async()=>body})});
    const query = () => sql`SELECT * FROM sample WHERE id = ${42}`;
    for(let i=0;i<200;i++) await query();
    const times=[];
    for(let run=0;run<7;run++){
      const n=Math.ceil(35000/size);
      const t=performance.now();
      for(let i=0;i<n;i++) {
        const result=await query();
        if(result.length!==size || (arrayMode?result[0][6]:result[0].c6)!==42) throw Error('bad rows');
      }
      times.push((performance.now()-t)*1000/n);
    }
    console.log(size,arrayMode?'array':'object',times.sort((a,b)=>a-b)[3].toFixed(2),'us');
  }
}
