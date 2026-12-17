//! 训练集抽样与对话标注批次。
use super::*;

const TRAIN: &str = "split='train' AND stale=0 AND layer!='attachment'
 AND (sentence_hash=0 OR sentence_hash NOT IN
 (SELECT sentence_hash FROM pool WHERE split IN ('calibration','blind_test') AND sentence_hash!=0))";

fn scope() -> String {
    format!("{TRAIN} AND (json_array_length(?1)=0 OR book IN (SELECT value FROM json_each(?1)))")
}

fn snapshot(db: &Connection, id: i64) -> Result<Value> {
    let s = Workspace::sample(db, "", id)?;
    if s["status"] != "pending"
        || s["split"] != "train"
        || s["stale"] != 0
        || s["point"]["initial_tier"] != "fast_local"
        || s["point"]["kind"] != "select_sense"
    {
        return Err(format!("样本 {id} 已移出可用训练池").into());
    }
    let p = &s["point"];
    let sentence = &s["sentence"];
    let chars: Vec<_> = sentence["sentence_text"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .collect();
    let start = s["sentence_start"].as_u64().unwrap();
    let range = |r: &Value| {
        let pos = |i: usize| {
            (r[i].as_u64().unwrap_or_default().saturating_sub(start) as usize).min(chars.len())
        };
        pos(0)..pos(1)
    };
    let target = range(&p["target_char_range"]);
    if target.is_empty() {
        return Err(format!("样本 {id} 目标超出句子范围").into());
    }
    let marked = format!(
        "{}【{}】{}",
        chars[..target.start].iter().collect::<String>(),
        chars[target.clone()].iter().collect::<String>(),
        chars[target.end..].iter().collect::<String>()
    );
    let head = chars
        .get(range(&p["head_char_range"]))
        .unwrap_or_default()
        .iter()
        .collect::<String>();
    let choices: BTreeMap<_, _> = p["options"]
        .as_array()
        .ok_or("缺少候选项")?
        .iter()
        .map(|o| {
            (
                o["option_id"].as_str().unwrap(),
                json!([o["label"], o["gloss"]]),
            )
        })
        .collect();
    Ok(
        json!({"id":id,"book":s["book_id"],"anchor":s["anchor_id"],"category":s["category"],"version":s["text_version"],"choices":choices,"text":marked,"head":head,"prev":sentence["prev_sentence"],"next":sentence["next_sentence"]}),
    )
}

impl Workspace {
    pub fn set_period(&self, book: &str, period: &str) -> Result<()> {
        self.with_write_db(|db| {
            db.execute(
                "INSERT OR REPLACE INTO corpus_periods VALUES(?,?)",
                params![book, period.trim()],
            )?;
            Ok(())
        })
    }

    pub fn training_stats(&self, books: &[String]) -> Result<Value> {
        self.with_read_db(|db|{
 let sql=format!("SELECT category,selected,
 CASE WHEN status='pending' AND origin IS NULL AND assisted=0 AND note='' THEN 'available'
 WHEN status='pending' AND origin IN ('random','chat_reserved') THEN 'reserved'
 WHEN status='review' AND provenance='llm_synth' THEN 'review'
 WHEN status='confirmed' AND selected IS NOT NULL AND origin IN ('manual','random','synthesis','legacy')
 AND provenance IN ('human','assisted','llm_verified','llm_corrected','legacy')
 AND (coalesce(options,'')='' OR instr(','||options||',',','||selected||',')>0) THEN
 CASE WHEN provenance='human' THEN 'human' WHEN model LIKE 'chat:%' THEN 'chat'
 WHEN model IS NOT NULL THEN 'api' ELSE 'other' END END AS kind,count(*)
 FROM pool WHERE {} GROUP BY category,selected,kind",scope());
 let mut q=db.prepare(&sql)?;
 let counts=q.query_map([serde_json::to_string(books)?],|r|Ok(json!({"category":r.get::<_,String>(0)?,"sense":r.get::<_,Option<String>>(1)?,"kind":r.get::<_,Option<String>>(2)?,"n":r.get::<_,usize>(3)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
 let mut q=db.prepare("SELECT id,category,model,remaining,revision FROM chat_batches WHERE remaining>0 ORDER BY id DESC")?;
 let batches=q.query_map([],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"category":r.get::<_,String>(1)?,"model":r.get::<_,String>(2)?,"remaining":r.get::<_,usize>(3)?,"revision":r.get::<_,i64>(4)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
 Ok(json!({"counts":counts,"batches":batches}))
 })
    }

    pub fn training_draw(&self, req: &Value, guide: &Value) -> Result<Value> {
        self.with_write_db(|db|{
 let tx=db.transaction()?;
 let mode=req["mode"].as_str().ok_or("缺少抽样方式")?;
 let category=req["category"].as_str().ok_or("缺少条目")?;
 let model=req["model"].as_str().unwrap_or_default().trim();
 let limit=req["amount"].as_u64().filter(|n|*n>0).ok_or("请填写正整数")? as usize;
 let books=serde_json::to_string(&req["books"])?;
 let focus=req["focus"].as_str().unwrap_or("");
 let keyword=req["keyword"].as_str().unwrap_or("");
 let rule=req["rule"].as_str().unwrap_or("");
 let condition=match mode{
 "chat"|"pilot"|"synthesis"=>"status='pending' AND origin IS NULL AND assisted=0 AND note=''",
 "audit"|"uncertain"=>"status='review' AND provenance='llm_synth'",
 "doubt"=>"status='doubt' AND model LIKE 'chat:%' AND reason NOT LIKE 'X：%'",
 "exclude"=>"status='doubt' AND model LIKE 'chat:%' AND reason LIKE 'X：%'",
 _=>return Err("未知队列".into())
 };
 let order=if mode=="uncertain"{"confidence IS NULL,confidence,random()"}else if mode=="audit"{"random()"}else{"genre_rank,random()"};
 let sql=format!("WITH candidates AS (
 SELECT id,genre,confidence,row_number() OVER(PARTITION BY book ORDER BY random()) book_rank
 FROM pool WHERE {} AND category=?2 AND ({condition}) AND instr(excerpt,?3)>0
 AND instr(coalesce(rule_id,''),?4)>0),
 ranked AS (SELECT id,confidence,row_number() OVER(PARTITION BY genre ORDER BY book_rank,random()) genre_rank FROM candidates)
 SELECT id FROM ranked ORDER BY {order}",scope());
 let mut items=Vec::new();
 let mut rows=Vec::new();
 let mut query=tx.prepare_cached(&format!("SELECT {},split FROM pool WHERE id=?",Self::ROW_COLUMNS))?;
 let mut q=tx.prepare(&sql)?;
 for id in q.query_map(params![books,category,keyword,rule],|r|r.get::<_,i64>(0))?{
 let id=id?;
 if !focus.is_empty(){
 let p=Self::sample(&tx,"",id)?;
 if !p["point"]["options"].as_array().is_some_and(|opts|opts.iter().any(|o|o["is_fallback"]==true && o["option_id"]==focus)){continue}
 }
 if mode=="chat"{
 let mut item=snapshot(&tx,id)?;
 item["number"]=json!(items.len()+1);
 items.push(item);
 }else{
 let mut row=query.query_row([id],Self::row)?;
 if mode=="pilot"{
 let origin=if focus.is_empty() && keyword.is_empty() && rule.is_empty(){"random"}else{"manual"};
 tx.execute("UPDATE samples SET origin=? WHERE id=?",params![origin,id])?;
 row["origin"]=json!(origin);
 }
 rows.push(row);
 }
 if items.len()+rows.len()>=limit{break}
 }
 drop(q);
 drop(query);
 if mode!="chat"{tx.commit()?;return Ok(json!(rows))}
 if items.is_empty(){return Err("没有符合条件的待标注样本".into())}
 if model.is_empty(){return Err("请填写模型名".into())}
 for item in &items{
 tx.execute("UPDATE samples SET origin='chat_reserved' WHERE id=?",[item["id"].as_i64().unwrap()])?;
 }
 tx.execute("INSERT INTO chat_batches(category,revision,model,items,remaining) VALUES(?,?,?,?,?)",params![category,guide["version"].as_i64().unwrap_or_default(),model,serde_json::to_string(&items)?,items.len()])?;
 let batch=tx.last_insert_rowid();
 tx.commit()?;
 Ok(json!(batch))
 })
    }

    pub fn chat_batch(&self, id: i64, guide: &Value, action: &str, text: &str) -> Result<Value> {
        self.with_write_db(|db|{
 let tx=db.transaction()?;
 let (category,revision,model,raw)=tx.query_row("SELECT category,revision,model,items FROM chat_batches WHERE id=?",[id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?)))?;
 let mut items:Vec<Value>=serde_json::from_str(&raw)?;
 let mut invalid=Vec::new();
 let (mut imported,mut skipped)=(0,0);
 if action=="release"{
 for item in &items{
 tx.execute("UPDATE samples SET origin=NULL WHERE id=? AND book=? AND anchor_id=? AND origin='chat_reserved' AND status='pending'",params![item["id"].as_i64(),item["book"].as_str(),item["anchor"].as_str()])?;
 }
 items.clear();
 }else{
 if action=="open"{return Ok(json!({"items":items,"prompt":guide["prompt"],"category":category,"model":model,"revision":revision}))}
 if action!="import"{return Err("未知批次操作".into())}
 let mut eligible=tx.prepare(&format!("SELECT EXISTS(SELECT 1 FROM pool WHERE {TRAIN} AND id=? AND book=? AND version=? AND anchor_id=? AND category=? AND origin='chat_reserved' AND status='pending')"))?;
 for line in text.lines().map(str::trim).filter(|l|!l.is_empty()&&!l.starts_with("~~~")&&!l.starts_with("```")){
 let mut cols=line.splitn(4,'\t').map(str::trim);
 let key=cols.next().unwrap().trim_start_matches('\u{feff}');
 if matches!(key,"编号"|"完整编号"|"序号") || key.eq_ignore_ascii_case("id"){continue}
 let Some(pos)=items.iter().position(|v|key==format!("{id}-{:03}",v["number"].as_u64().unwrap())) else {
 if key.strip_prefix(&format!("{id}-")).is_some_and(|n|n.len()==3 && n.parse::<u32>().is_ok()){skipped+=1}else{invalid.push(line)}
 continue
 };
 let item=&items[pos];
 let sid=item["id"].as_i64().unwrap();
 let active:bool=eligible.query_row(params![sid,item["book"].as_str(),item["version"].as_str(),item["anchor"].as_str(),category],|r|r.get(0))?;
 let choice=cols.next().unwrap_or("");
 let doubt=matches!(choice,"?"|"X");
 let current=if active{snapshot(&tx,sid).ok()}else{None};
 if current.as_ref().is_none_or(|s|s["text"]!=item["text"] || (!doubt && item["choices"].get(choice).is_some() && s["choices"].get(choice).is_none())){
 tx.execute("UPDATE samples SET origin=NULL WHERE id=? AND book=? AND anchor_id=? AND status='pending' AND origin='chat_reserved'",params![sid,item["book"].as_str(),item["anchor"].as_str()])?;
 items.remove(pos);
 skipped+=1;
 continue
 }
 let raw=cols.next().unwrap_or("");
 let score=match raw {
 ""=>Some(0.5),
 v=>match v.strip_suffix(['%','％']) {
 Some(p)=>p.trim().parse::<f64>().ok().map(|n|n/100.0),
 None=>v.parse::<f64>().ok()
 }
 };
 let Some(confidence)=score.filter(|v|(0.0..=1.0).contains(v)) else{invalid.push(line);continue};
 if !doubt && item["choices"].get(choice).is_none(){invalid.push(line);continue}
 let reason=cols.next().unwrap_or("");
 let selected=(!doubt).then_some(choice);
 let reason=if doubt{format!("{choice}：{reason}")}else{reason.to_string()};
 tx.execute("UPDATE samples SET origin='synthesis',assisted=1,provenance='llm_synth',status=?1,model=?2,confidence=?3,reason=?4,selected=?5,suggestion=?5,rubric_version=?6,updated_at=?7 WHERE id=?8",
 params![if doubt{"doubt"}else{"review"},format!("chat:{model}"),confidence,reason,selected,revision,now_epoch_secs(),item["id"].as_i64()])?;
 items.remove(pos);
 imported+=1;
 }
 }
 tx.execute("UPDATE chat_batches SET items=?,remaining=? WHERE id=?",params![serde_json::to_string(&items)?,items.len(),id])?;
 tx.commit()?;
 Ok(json!({"remaining":items.len(),"invalid":invalid,"imported":imported,"skipped":skipped}))
 })
    }
}
