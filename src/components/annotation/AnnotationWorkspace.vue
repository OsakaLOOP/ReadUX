<script setup lang="ts">
import { ref, watch } from "vue";
import { BookOpen, Check, ChevronLeft, ChevronRight, CircleCheck, Download, ListChecks, Pause, Play, RotateCcw, Search, SkipForward, Sparkles, X } from "@lucide/vue";
import type { LibraryBookSummary } from "../../reader/library";
import { categoryName, layers, states, useAnnotation } from "./useAnnotation";
const props = defineProps<{ books: LibraryBookSummary[]; initialBook: string }>();
const {
  book, chapters, total, done, rows, busy, stopping, message, error, status, layer, category, chapter, query, key,
  dialog, batch, limit, tasks, pending, current, currentId, currentChapter, detail, position, page, pageSize, visible, scope,
  filtered, counts, categories, confirmed, note, choice, segments, openBook, extract, save, ask, suggest, download, go,
} = useAnnotation(props.books, props.initialBook);
const list = ref<HTMLElement>();
const content = ref<HTMLElement>();
watch(currentId, () => {
  list.value?.querySelector("[aria-current=true]")?.scrollIntoView({ block: "nearest" });
  content.value?.scrollTo(0, 0);
}, { flush: "post" });
</script>
<template>
  <main class="annotation" aria-label="消歧标注">
    <div class="bar">
      <h1><ListChecks :size="19" />消歧标注</h1>
      <select v-model="book" class="books" aria-label="标注书籍" :disabled="!!busy" @change="openBook">
        <option v-for="b in books" :key="b.id" :value="b.id">{{ b.title }}</option>
      </select>
      <button v-if="busy === '正在提取' || busy === '模型标注'" :disabled="stopping" @click="stopping = true">
        <Pause :size="15" />{{ stopping ? '正在暂停' : '暂停' }}
      </button>
      <button v-else-if="total > done.size" :disabled="!!busy" class="primary" @click="extract">
        <Play :size="14" />{{ done.size ? '继续提取' : '提取全书' }}
      </button>
      <div v-if="total" class="progress" :title="'已提取 ' + done.size + ' / ' + total + ' 个分析单元'">
        <progress :max="total" :value="done.size" />{{ done.size }} / {{ total }} 段
      </div>
      <span class="grow" />
      <button :disabled="!!busy || !pending.length" @click="ask(true)"><Sparkles :size="15" />批量标注</button>
      <button :disabled="!!busy || !confirmed" title="导出全书已确认样本为 JSONL" @click="download"><Download :size="15" />导出已确认 {{ confirmed }}</button>
    </div>
    <div v-if="error" role="alert" class="notice">{{ error }}<button title="关闭" @click="error = ''"><X :size="15" /></button></div>
    <div v-if="!rows.length" class="empty">
      <BookOpen :size="34" :stroke-width="1.4" />
      <strong>{{ !books.length ? '书架中暂无书籍' : busy || (total > done.size ? '尚未提取样本' : '没有可标注的样本') }}</strong>
      <span>{{ message }}</span>
      <button v-if="book && !total && !busy" @click="openBook"><RotateCcw :size="14" />重新读取</button>
    </div>
    <template v-else>
      <div class="filters">
        <select v-model="layer" aria-label="对象类型"><option value="">全部类型</option>
          <option v-for="(name,id) in layers" :key="id" :value="id">{{ name }}</option>
        </select>
        <select v-model="category" aria-label="词条或挂靠类型"><option value="">全部对象</option>
          <option v-for="id in categories" :key="id" :value="id">{{ categoryName(id) }}</option>
        </select>
        <select v-model="chapter" aria-label="章节"><option value="">全部章节</option>
          <option v-for="c in chapters" :key="c.id" :value="c.id">{{ c.title }}</option>
        </select>
        <label class="search"><Search :size="15" /><input v-model="query" type="search" placeholder="搜索原文或词条" /></label>
        <button class="icon" title="清除筛选" @click="layer = category = chapter = status = query = ''"><RotateCcw :size="14" /></button>
        <span class="grow" />
        <span role="status">{{ busy === '模型标注' ? message : busy || message }}</span>
      </div>
      <nav class="tabs" aria-label="标注状态">
        <button :class="{ active: !status }" @click="status = ''">全部 <b>{{ scope.length }}</b></button>
        <button v-for="(name,id) in states" :key="id" :class="{active: status === id}" @click="status = id">{{ name }} <b>{{ counts[id] }}</b></button>
      </nav>
      <div class="workspace">
        <aside>
          <div ref="list" class="items">
            <button v-for="r in visible" :key="r.id" :aria-current="r.id === currentId" @click="currentId = r.id">
              <span class="row"><strong lang="ja">{{ r.surface || categoryName(r.category) }}</strong><small>{{ layers[r.layer] }}</small>
                <span class="grow"/><small :class="r.status">{{ states[r.status] }}</small></span>
              <span class="excerpt" lang="ja">{{ r.excerpt }}</span>
            </button>
            <div v-if="!filtered.length" class="empty">没有符合条件的样本</div>
          </div>
          <div class="foot">
            <button title="上一页" :disabled="!page" @click="go((page-1)*pageSize)"><ChevronLeft :size="16"/></button>
            {{ filtered.length ? page + 1 : 0 }} / {{ Math.ceil(filtered.length / pageSize) }}
            <button title="下一页" :disabled="(page+1)*pageSize >= filtered.length" @click="go((page+1)*pageSize)"><ChevronRight :size="16"/></button>
          </div>
        </aside>
        <section v-if="current && detail" class="editor">
          <div class="title">
            <strong>{{ layers[current.layer] }} · {{ categoryName(current.category) }}</strong>
            <small class="chapter">{{ currentChapter }} · 第 {{ current.offset + 1 }} 字</small>
            <span class="grow" />
            <button title="上一条" :disabled="!position" @click="go(position-1)"><ChevronLeft :size="16"/></button>
            {{ position+1 }} / {{ filtered.length }}
            <button title="下一条" :disabled="position+1 >= filtered.length" @click="go(position+1)"><ChevronRight :size="16"/></button>
          </div>
          <div ref="content" class="content">
            <div lang="ja" class="context">
              <p v-if="detail.sentence.prev_sentence">{{ detail.sentence.prev_sentence }}</p>
              <p class="sentence"><span v-for="(s,i) in segments" :key="i" :class="s.kind">{{ s.text }}</span></p>
              <p v-if="detail.sentence.next_sentence">{{ detail.sentence.next_sentence }}</p>
            </div>
            <div class="row subhead">
              <strong>{{ current.layer === 'attachment' ? '依存目标' : '候选义项' }}</strong>
              <small>{{ detail.point.options.length }} 项</small>
              <span class="grow"/>
              <button v-if="detail.status === 'pending' || detail.status === 'review'" :disabled="!!busy" @click="ask(false)">
                <Sparkles :size="14"/>{{ detail.suggestion ? '重新标注' : 'DeepSeek 标注' }}
              </button>
            </div>
            <div v-if="detail.suggestion" class="reason">
              <strong>DeepSeek Flash · {{ detail.point.options.find(o => o.option_id === detail?.suggestion)?.label }}</strong>
              {{ detail.reason }}
            </div>
            <div class="choices">
              <label v-for="(o,i) in detail.point.options" :key="o.option_id" :class="{chosen:choice===o.option_id}">
                <input type="radio" v-model="choice" :value="o.option_id" name="choice" @change="($event.target as HTMLInputElement).blur()" />
                <span class="option">
                  <span class="row"><strong>{{ o.label }}</strong>
                    <small v-if="o.is_fallback">{{ current.layer === 'attachment' ? '原挂靠' : '规则主选' }}</small>
                    <small v-if="detail.suggestion === o.option_id" class="review">模型建议</small>
                    <CircleCheck v-if="detail.selected_option_id === o.option_id" :size="15" class="confirmed"/>
                  </span>
                  <span v-if="o.gloss">{{ o.gloss }}</span>
                  <span v-else-if="detail.point.candidate_heads[i]">句中第 {{ detail.point.candidate_heads[i].head_char_range[0] - detail.sentence_start + 1 }} 字</span>
                </span>
              </label>
            </div>
            <input v-model="note" class="note" placeholder="备注（可选）" aria-label="标注备注" />
          </div>
          <div class="foot actions">
            <small :class="detail.status">{{ states[detail.status] }}</small>
            <button v-if="detail.status !== 'pending'" :disabled="!!busy" @click="save('pending')"><RotateCcw :size="14"/>{{ detail.status === 'review' ? '驳回建议' : '撤回' }}</button>
            <span class="grow"/>
            <button :disabled="!!busy" @click="save('skipped')"><SkipForward :size="15"/>跳过</button>
            <button class="primary" :disabled="!choice || !!busy" @click="save('confirmed')">
              <Check :size="16"/>{{ detail.suggestion ? choice === detail.suggestion ? '批准建议' : '改选并确认' : '确认标注' }}
            </button>
          </div>
        </section>
        <div v-else class="empty">{{ current ? '读取中…' : '暂无样本' }}</div>
      </div>
    </template>
    <dialog ref="dialog" aria-label="DeepSeek 标注">
      <form @submit.prevent="suggest">
        <h2><Sparkles :size="17"/>DeepSeek Flash</h2>
        <label v-if="batch">本次标注数量<input type="number" v-model.number="limit" min="1" max="100" required /></label>
        <label>API Key<input type="password" v-model="key" autocomplete="off" placeholder="留空使用 DEEPSEEK_API_KEY" /></label>
        <p>将向 DeepSeek 发送{{ batch ? '筛选结果中前' : '当前' }} {{ tasks.length }} 条样本的原句、相邻句及候选项。建议需人工审批。</p>
        <div class="row"><span class="grow"/><button type="button" @click="dialog?.close()">取消</button>
          <button type="submit" class="primary" :disabled="!tasks.length">发送 {{ tasks.length }} 条</button>
        </div>
      </form>
    </dialog>
  </main>
</template>
<style scoped src="./workspace.css"></style>
