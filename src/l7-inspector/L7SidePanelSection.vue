<script setup lang="ts">
import { computed, ref } from "vue";
import { ChevronDown, ChevronRight, Copy, Check } from "@lucide/vue";
import GraphHubIcon from "../components/common/GraphHubIcon.vue";
import { classifyIndependentBunsetsu, type CharRange, type L7CorpusIndex, type L7FocusContext } from "./l7Model";
import {
  ADJUSTMENT_LABELS,
  BUNSETSU_POSITION_LABELS,
  CASE_MARKER_KIND_LABELS,
  CASE_ROLE_META,
  CLAUSE_KIND_META,
  DIAGNOSTIC_LABELS,
  FIXED_GROUP_LABELS,
  MODIFICATION_META,
  PHRASE_KIND_META,
  QUOTE_SCOPE_META,
  ROOT_ROLE_META,
  STATUS_LABELS,
  UD_POS_META,
  WORD_FORMATION_META,
  formatEvidence,
  formatIdentityShort,
  formatPosChinese,
  resolveDepLabelMeta,
} from "./l7Taxonomy";

const props = defineProps<{
  corpus: L7CorpusIndex;
  focus: L7FocusContext | null;
  mode?: "full" | "strip";
}>();

const emit = defineEmits<{
  focusRange: [range: CharRange];
  hoverRange: [range: CharRange | null];
  openSentenceDrawer: [];
}>();

const showTechnical = ref(false);
const copied = ref(false);

const primaryMeta = computed(() => {
  const pos = props.focus?.primaryToken?.identity.ud_pos;
  return pos ? UD_POS_META[pos] : null;
});

const headTargetBunsetsu = computed(() => {
  const key = props.focus?.bunsetsu?.targetGlobalKey;
  return key ? props.corpus.bunsetsuByKey.get(key) ?? null : null;
});

const independentRole = computed(() => {
  const f = props.focus;
  if (!f?.bunsetsu) return null;
  if (f.outgoingCase.length > 0 || f.outgoingMods.length > 0) return null;
  return classifyIndependentBunsetsu(f.bunsetsu, {
    hasOutgoingEdge: false,
    hasIncomingEdge: f.incomingCase.length > 0 || f.incomingMods.length > 0 || f.bunsetsuChildren.length > 0,
    quoteScopes: f.quoteScopes,
  });
});

const hasFallbackDep = computed(() => {
  const f = props.focus;
  if (!f?.bunsetsu || !headTargetBunsetsu.value) return false;
  if (independentRole.value) return false;
  if (f.outgoingCase.length > 0 || f.outgoingMods.length > 0) return false;
  if (f.logicalSentence && !f.logicalSentence.bunsetsuGlobalKeys.includes(headTargetBunsetsu.value.globalKey)) {
    return false;
  }
  const dep = f.bunsetsu.dep_label;
  if (!dep || dep === "ROOT" || dep === "punct") return false;
  return f.bunsetsu.head_identity.ud_pos !== "PUNCT" && f.bunsetsu.head_identity.ud_pos !== "SYM";
});

const hasRelations = computed(() => {
  const f = props.focus;
  if (!f) return false;
  return (
    Boolean(independentRole.value)
    || f.outgoingCase.length > 0
    || f.incomingCase.length > 0
    || f.outgoingMods.length > 0
    || f.incomingMods.length > 0
    || hasFallbackDep.value
  );
});

function copyFocusJson() {
  if (!props.focus) return;
  const payload = {
    range: props.focus.range,
    unitIndex: props.focus.unitIndex,
    tokens: props.focus.tokens.map((t) => ({
      surface: t.surface,
      morpheme_index: t.morpheme_index,
      ginza_token_id: t.ginza_token_id,
      bunsetu_position: t.bunsetu_position,
      bunsetu_bi_label: t.bunsetu_bi_label,
      norm_form: t.norm_form,
      identity: t.identity,
    })),
    word_formations: props.focus.wordFormations,
    bunsetsu: props.focus.bunsetsu,
    phrases: props.focus.phrases,
    clauses: props.focus.clauses,
    quote_scopes: props.focus.quoteScopes,
    logical_sentence: props.focus.logicalSentence,
    case_relations: {
      outgoing: props.focus.outgoingCase,
      incoming: props.focus.incomingCase,
    },
    modifications: {
      outgoing: props.focus.outgoingMods,
      incoming: props.focus.incomingMods,
    },
  };
  void navigator.clipboard.writeText(JSON.stringify(payload, null, 2)).then(() => {
    copied.value = true;
    window.setTimeout(() => { copied.value = false; }, 1600);
  });
}

function posStyle(pos: keyof typeof UD_POS_META) {
  const meta = UD_POS_META[pos];
  return {
    color: meta.color,
    background: meta.softBg,
    borderColor: meta.border,
  };
}
</script>

<template>
  <!-- 紧凑摘要条模式：用于“词典优先”时嵌入词典上方 -->
  <section v-if="focus && mode === 'strip'" class="l7-strip" aria-label="L7 语法身份摘要">
    <div class="l7-strip__row">
      <span
        v-if="focus.primaryToken && primaryMeta"
        class="l7-badge l7-badge--pos"
        :style="posStyle(focus.primaryToken.identity.ud_pos)"
      >
        {{ formatIdentityShort(focus.primaryToken.identity.ud_pos, focus.primaryToken.identity.subkind) }}
      </span>
      <span
        v-if="focus.primaryToken?.identity.entity_label"
        class="l7-badge l7-badge--entity"
      >
        实体 · {{ focus.primaryToken.identity.entity_label }}
      </span>
      <span
        v-for="wf in focus.wordFormations"
        :key="wf.globalKey"
        class="l7-badge"
        :style="{
          color: WORD_FORMATION_META[wf.kind].color,
          background: WORD_FORMATION_META[wf.kind].softBg,
          borderColor: WORD_FORMATION_META[wf.kind].border,
        }"
      >
        {{ WORD_FORMATION_META[wf.kind].label }}「{{ wf.surface }}」→ {{ formatPosChinese(wf.overall_identity.ud_pos, wf.overall_identity.subkind) }}
      </span>
      <span
        v-for="fg in focus.fixedGroups"
        :key="fg.globalKey"
        class="l7-badge l7-badge--fixed"
      >
        {{ FIXED_GROUP_LABELS[fg.groupKind]?.label ?? fg.groupKind }}「{{ fg.surface }}」
      </span>
      <span
        v-if="focus.primaryToken?.identity.status === 'candidate'"
        class="l7-badge l7-badge--candidate"
      >
        多义候选
      </span>
    </div>
    <div v-if="focus.outgoingCase.length || focus.outgoingMods.length || focus.bunsetsu?.dep_label === 'ROOT'" class="l7-strip__rel">
      <span v-if="focus.bunsetsu?.dep_label === 'ROOT'" class="l7-chip l7-chip--root">句根</span>
      <button
        v-for="cr in focus.outgoingCase"
        :key="cr.globalKey"
        type="button"
        class="l7-rel-pill"
        :style="{ borderColor: CASE_ROLE_META[cr.role].border, color: CASE_ROLE_META[cr.role].color }"
        @mouseenter="cr.globalPredicateRange && emit('hoverRange', cr.globalPredicateRange)"
        @mouseleave="emit('hoverRange', null)"
        @click="cr.globalPredicateRange && emit('focusRange', cr.globalPredicateRange)"
      >
        {{ CASE_ROLE_META[cr.role].short }}<template v-if="cr.marker_surface">({{ cr.marker_surface }})</template> → {{ cr.predicateSurface }}
      </button>
      <button
        v-for="m in focus.outgoingMods"
        :key="m.globalKey"
        type="button"
        class="l7-rel-pill"
        :style="{ borderColor: MODIFICATION_META[m.method].border, color: MODIFICATION_META[m.method].color }"
        @mouseenter="emit('hoverRange', m.globalHeadRange)"
        @mouseleave="emit('hoverRange', null)"
        @click="emit('focusRange', m.globalHeadRange)"
      >
        {{ MODIFICATION_META[m.method].short }} → {{ m.headSurface }}
      </button>
    </div>
  </section>

  <!-- 完整 L7 侧栏分区 -->
  <section v-else-if="focus" class="l7-panel" aria-label="L7 句法与语法身份分析">
    <header class="l7-panel__header">
      <h2 class="dock-section-title">L7 句法与身份</h2>
      <div class="l7-panel__tools">
        <button
          v-if="focus.logicalSentence"
          type="button"
          class="l7-tool-btn"
          title="展开当前逻辑句的 L7 结构图"
          @click="emit('openSentenceDrawer')"
        >
          <GraphHubIcon :size="13" aria-hidden="true" />
          <span>当前句结构图</span>
        </button>
        <button
          type="button"
          class="l7-tool-btn"
          :title="copied ? '已复制' : '复制当前焦点 L7 JSON'"
          @click="copyFocusJson"
        >
          <Check v-if="copied" :size="13" aria-hidden="true" />
          <Copy v-else :size="13" aria-hidden="true" />
          <span>{{ copied ? "已复制" : "JSON" }}</span>
        </button>
      </div>
    </header>

    <!-- 第一层：核心语法身份、构词与固定表达 -->
    <div class="l7-block">
      <div class="l7-block__label">语法身份（L7.1）</div>
      <div class="l7-identity-list">
        <div
          v-if="focus.primaryToken && primaryMeta"
          class="l7-identity-main"
        >
          <span class="l7-badge l7-badge--pos" :style="posStyle(focus.primaryToken.identity.ud_pos)">
            {{ formatIdentityShort(focus.primaryToken.identity.ud_pos, focus.primaryToken.identity.subkind) }}
          </span>
          <span
            v-if="focus.primaryToken.identity.entity_label"
            class="l7-badge l7-badge--entity"
          >
            实体 · {{ focus.primaryToken.identity.entity_label }}
          </span>
          <span
            v-if="focus.primaryToken.identity.status !== 'observed'"
            class="l7-badge l7-badge--candidate"
          >
            {{ STATUS_LABELS[focus.primaryToken.identity.status].label }}
          </span>
          <span v-if="focus.bunsetsu?.is_predicate && focus.bunsetsu?.dep_label !== 'ROOT'" class="l7-badge l7-badge--pred">谓语核心</span>
          <span v-if="focus.bunsetsu?.dep_label === 'ROOT'" class="l7-badge l7-badge--root">{{ ROOT_ROLE_META.label }}</span>
        </div>

        <!-- 备选多义身份 -->
        <div
          v-if="focus.tokens.some((t) => t.identity.candidate_identities.length)"
          class="l7-subrow l7-subrow--warn"
        >
          <span class="l7-subrow__k">备选身份</span>
          <span class="l7-subrow__v">
            <template v-for="tok in focus.tokens.filter((t) => t.identity.candidate_identities.length)" :key="tok.morpheme_index">
              <strong lang="ja">{{ tok.surface }}</strong>:
              {{ tok.identity.candidate_identities.map(([p, s]) => formatIdentityShort(p, s)).join(" / ") }}
            </template>
          </span>
        </div>

        <!-- 词级构词 -->
        <div
          v-for="wf in focus.wordFormations"
          :key="wf.globalKey"
          class="l7-subrow"
          @mouseenter="emit('hoverRange', wf.globalRange)"
          @mouseleave="emit('hoverRange', null)"
        >
          <span class="l7-subrow__k">{{ WORD_FORMATION_META[wf.kind].label }}</span>
          <span class="l7-subrow__v">
            <strong lang="ja">{{ wf.surface }}</strong>
            <span class="l7-arrow">→</span>
            <span class="l7-inline-tag" :style="posStyle(wf.overall_identity.ud_pos)">
              {{ formatIdentityShort(wf.overall_identity.ud_pos, wf.overall_identity.subkind) }}
            </span>
            <span v-if="wf.overall_identity.entity_label" class="l7-muted"> · ENE:{{ wf.overall_identity.entity_label }}</span>
          </span>
        </div>

        <!-- 固定功能表达 -->
        <div
          v-for="fg in focus.fixedGroups"
          :key="fg.globalKey"
          class="l7-subrow"
          @mouseenter="emit('hoverRange', fg.globalRange)"
          @mouseleave="emit('hoverRange', null)"
        >
          <span class="l7-subrow__k">固定聚合</span>
          <span class="l7-subrow__v">
            <strong lang="ja">{{ fg.surface }}</strong>
            <span class="l7-muted">（{{ FIXED_GROUP_LABELS[fg.groupKind]?.label ?? fg.groupKind }}）</span>
          </span>
        </div>
      </div>
    </div>

    <!-- 第一层续：直接依存与格/修饰关系 -->
    <div v-if="hasRelations" class="l7-block">
      <div class="l7-block__label">句法关系（L7.2 / L7.4）</div>
      <div class="l7-relations">
        <!-- 作为论元指向谓语 -->
        <button
          v-for="cr in focus.outgoingCase"
          :key="`out-cr:${cr.globalKey}`"
          type="button"
          class="l7-rel-card"
          @mouseenter="cr.globalPredicateRange && emit('hoverRange', cr.globalPredicateRange)"
          @mouseleave="emit('hoverRange', null)"
          @click="cr.globalPredicateRange && emit('focusRange', cr.globalPredicateRange)"
        >
          <span class="l7-rel-card__tag" :style="{ color: CASE_ROLE_META[cr.role].color, background: CASE_ROLE_META[cr.role].softBg }">
            {{ CASE_ROLE_META[cr.role].label }}
          </span>
          <span class="l7-rel-card__body">
            <span lang="ja">{{ cr.fullArgumentSurface }}</span>
            <span v-if="cr.marker_surface" class="l7-marker" lang="ja">{{ cr.marker_surface }}</span>
            <span class="l7-arrow">→</span>
            <strong lang="ja">{{ cr.predicateSurface }}</strong>
          </span>
          <span class="l7-rel-card__meta">{{ CASE_MARKER_KIND_LABELS[cr.marker_kind] }}</span>
        </button>

        <!-- 作为修饰语指向被修饰中心 -->
        <button
          v-for="m in focus.outgoingMods"
          :key="`out-mod:${m.globalKey}`"
          type="button"
          class="l7-rel-card"
          @mouseenter="emit('hoverRange', m.globalHeadRange)"
          @mouseleave="emit('hoverRange', null)"
          @click="emit('focusRange', m.globalHeadRange)"
        >
          <span class="l7-rel-card__tag" :style="{ color: MODIFICATION_META[m.method].color, background: MODIFICATION_META[m.method].softBg }">
            {{ MODIFICATION_META[m.method].label }}
          </span>
          <span class="l7-rel-card__body">
            <span lang="ja">{{ m.fullModifierSurface }}</span>
            <span v-if="m.marker_surface" class="l7-marker" lang="ja">{{ m.marker_surface }}</span>
            <span class="l7-arrow">→</span>
            <strong lang="ja">{{ m.headSurface }}</strong>
          </span>
        </button>

        <!-- 独立成分（感叹/填充/插入语/独立呼语：不连接其他语素） -->
        <div
          v-if="independentRole && focus.bunsetsu"
          class="l7-rel-card l7-rel-card--subtle"
          @mouseenter="emit('hoverRange', focus.bunsetsu.globalHeadRange)"
          @mouseleave="emit('hoverRange', null)"
        >
          <span
            class="l7-rel-card__tag"
            :style="{ color: independentRole.color, background: independentRole.softBg }"
          >
            {{ independentRole.fullLabel }}
          </span>
          <span class="l7-rel-card__body">
            <strong lang="ja">{{ focus.bunsetsu.surface }}</strong>
          </span>
          <span class="l7-rel-card__meta">独立成分</span>
        </div>

        <!-- 兜底句法关系（仅在无出向格/修饰关系时展示，统一以中文名称命名） -->
        <button
          v-if="hasFallbackDep && focus.bunsetsu && headTargetBunsetsu"
          type="button"
          class="l7-rel-card l7-rel-card--subtle"
          @mouseenter="emit('hoverRange', headTargetBunsetsu.globalRange)"
          @mouseleave="emit('hoverRange', null)"
          @click="emit('focusRange', headTargetBunsetsu.globalRange)"
        >
          <span
            class="l7-rel-card__tag"
            :style="{
              color: resolveDepLabelMeta(focus.bunsetsu.dep_label).color,
              background: resolveDepLabelMeta(focus.bunsetsu.dep_label).softBg,
            }"
          >
            {{ resolveDepLabelMeta(focus.bunsetsu.dep_label).name }}
          </span>
          <span class="l7-rel-card__body">
            <span lang="ja">{{ focus.bunsetsu.constituentSurface }}</span>
            <span class="l7-arrow">→</span>
            <strong lang="ja">{{ headTargetBunsetsu.headSurface || headTargetBunsetsu.surface }}</strong>
          </span>
        </button>

        <!-- 作为谓语/中心承接的入边（论元 + 修饰语） -->
        <div v-if="focus.incomingCase.length || focus.incomingMods.length" class="l7-incoming">
          <div class="l7-incoming__title">
            承接成分（{{ focus.incomingCase.length + focus.incomingMods.length }}）
          </div>
          <div class="l7-incoming__list">
            <button
              v-for="cr in focus.incomingCase"
              :key="`in-cr:${cr.globalKey}`"
              type="button"
              class="l7-incoming-chip"
              :style="{ borderColor: CASE_ROLE_META[cr.role].border }"
              @mouseenter="emit('hoverRange', [cr.fullArgumentRanges[0][0], cr.fullArgumentRanges[cr.fullArgumentRanges.length - 1][1]])"
              @mouseleave="emit('hoverRange', null)"
              @click="emit('focusRange', cr.globalArgumentAnchorRange)"
            >
              <span :style="{ color: CASE_ROLE_META[cr.role].color }">{{ CASE_ROLE_META[cr.role].short }}</span>
              <span lang="ja">{{ cr.fullArgumentSurface }}<template v-if="cr.marker_surface">({{ cr.marker_surface }})</template></span>
            </button>
            <button
              v-for="m in focus.incomingMods"
              :key="`in-mod:${m.globalKey}`"
              type="button"
              class="l7-incoming-chip"
              :style="{ borderColor: MODIFICATION_META[m.method].border }"
              @mouseenter="emit('hoverRange', [m.fullModifierRanges[0][0], m.fullModifierRanges[m.fullModifierRanges.length - 1][1]])"
              @mouseleave="emit('hoverRange', null)"
              @click="emit('focusRange', m.globalModifierAnchorRange)"
            >
              <span :style="{ color: MODIFICATION_META[m.method].color }">{{ MODIFICATION_META[m.method].short }}</span>
              <span lang="ja">{{ m.fullModifierSurface }}</span>
            </button>
          </div>
        </div>
      </div>
    </div>

    <!-- 第二层：所属层级结构（文节 → 闭合词组 → 句法小句 → 嵌套范围 → 逻辑句） -->
    <div class="l7-block">
      <div class="l7-block__label">层级结构（悬停预览范围，点击切换焦点）</div>
      <div class="l7-hierarchy">
        <!-- 语法文节 -->
        <button
          v-if="focus.bunsetsu"
          type="button"
          class="l7-level-row"
          @mouseenter="emit('hoverRange', focus.bunsetsu.globalRange)"
          @mouseleave="emit('hoverRange', null)"
          @click="emit('focusRange', focus.bunsetsu.globalRange)"
        >
          <span class="l7-level-row__tag">文节</span>
          <span class="l7-level-row__content">
            <span class="l7-bunsetsu-split" lang="ja">
              <strong class="l7-bunsetsu-head">{{ focus.bunsetsu.headSurface }}</strong>
              <span
                v-if="focus.bunsetsu.headBaseSurface !== focus.bunsetsu.headSurface"
                class="l7-mini-note"
              >({{ focus.bunsetsu.headBaseSurface }})</span>
              <span v-if="focus.bunsetsu.attachmentSurface" class="l7-bunsetsu-att">{{ focus.bunsetsu.attachmentSurface }}</span>
            </span>
            <span v-if="focus.bunsetsu.adjustments.length" class="l7-mini-note">
              {{ focus.bunsetsu.adjustments.map((a) => ADJUSTMENT_LABELS[a] ?? a).join("；") }}
            </span>
          </span>
        </button>

        <!-- 闭合词组（由内到外） -->
        <button
          v-for="ph in focus.phrases"
          :key="ph.globalKey"
          type="button"
          class="l7-level-row"
          @mouseenter="emit('hoverRange', ph.globalRange)"
          @mouseleave="emit('hoverRange', null)"
          @click="emit('focusRange', ph.globalRange)"
        >
          <span
            class="l7-level-row__tag"
            :style="{ color: PHRASE_KIND_META[ph.kind].color, background: PHRASE_KIND_META[ph.kind].softBg }"
          >
            {{ PHRASE_KIND_META[ph.kind].short }}
          </span>
          <span class="l7-level-row__content">
            <span lang="ja" class="l7-ellipsis">{{ ph.surface }}</span>
            <span class="l7-mini-note">整体词类 {{ formatIdentityShort(ph.overall_identity.ud_pos, ph.overall_identity.subkind) }}</span>
          </span>
        </button>

        <!-- 句法小句（由内到外，保留非连续多段标识） -->
        <button
          v-for="cl in focus.clauses"
          :key="cl.globalKey"
          type="button"
          class="l7-level-row"
          @mouseenter="emit('hoverRange', cl.globalRange)"
          @mouseleave="emit('hoverRange', null)"
          @click="emit('focusRange', cl.globalTextRanges[0] ?? cl.globalRange)"
        >
          <span
            class="l7-level-row__tag"
            :style="{ color: CLAUSE_KIND_META[cl.kind].color, background: CLAUSE_KIND_META[cl.kind].softBg }"
          >
            {{ CLAUSE_KIND_META[cl.kind].short }}
          </span>
          <span class="l7-level-row__content">
            <span lang="ja" class="l7-clause-segs">
              <template v-for="(seg, idx) in cl.segments" :key="idx">
                <span v-if="idx > 0" class="l7-seg-gap">…</span>
                <span>{{ seg }}</span>
              </template>
            </span>
            <span class="l7-mini-note">
              {{ CLAUSE_KIND_META[cl.kind].label }}
              <template v-if="cl.segments.length > 1"> · 非连续 {{ cl.segments.length }} 段</template>
              <template v-if="cl.connective_surface"> · 接续「{{ cl.connective_surface }}」</template>
            </span>
          </span>
        </button>

        <!-- 嵌套引号/括号范围 -->
        <button
          v-for="qs in focus.quoteScopes"
          :key="qs.globalKey"
          type="button"
          class="l7-level-row"
          @mouseenter="emit('hoverRange', qs.globalRange)"
          @mouseleave="emit('hoverRange', null)"
          @click="emit('focusRange', qs.globalRange)"
        >
          <span class="l7-level-row__tag">{{ QUOTE_SCOPE_META[qs.kind].short }}</span>
          <span class="l7-level-row__content">
            <span lang="ja" class="l7-ellipsis">{{ qs.surface }}</span>
            <span class="l7-mini-note">{{ QUOTE_SCOPE_META[qs.kind].label }} · 嵌套深度 {{ qs.depth }}</span>
          </span>
        </button>

        <!-- 逻辑句 -->
        <button
          v-if="focus.logicalSentence"
          type="button"
          class="l7-level-row"
          @mouseenter="emit('hoverRange', focus.logicalSentence.globalRange)"
          @mouseleave="emit('hoverRange', null)"
          @click="emit('openSentenceDrawer')"
        >
          <span class="l7-level-row__tag" :class="{ 'l7-level-row__tag--reconstructed': focus.logicalSentence.reconstructed }">
            {{ focus.logicalSentence.reconstructed ? "重整句" : "逻辑句" }}
          </span>
          <span class="l7-level-row__content">
            <span lang="ja" class="l7-ellipsis">{{ focus.logicalSentence.surface }}</span>
            <span class="l7-mini-note">
              {{ focus.logicalSentence.bunsetsuGlobalKeys.length }} 个文节
              <template v-if="focus.logicalSentence.diagnostics.length">
                · {{ focus.logicalSentence.diagnostics.map((d) => DIAGNOSTIC_LABELS[d] ?? d).join("；") }}
              </template>
            </span>
          </span>
        </button>
      </div>
    </div>

    <!-- 第三层：工程排查与多源对齐明细（默认折叠） -->
    <div class="l7-tech">
      <button type="button" class="l7-tech__toggle" @click="showTechnical = !showTechnical">
        <ChevronDown v-if="showTechnical" :size="14" aria-hidden="true" />
        <ChevronRight v-else :size="14" aria-hidden="true" />
        <span>语素对齐与判定证据（{{ focus.tokens.length }} 个语素）</span>
      </button>

      <div v-if="showTechnical" class="l7-tech__body">
        <table class="l7-token-table">
          <thead>
            <tr>
              <th>表层</th>
              <th>L7 身份</th>
              <th>UniDic</th>
              <th>GiNZA 位序</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="tok in focus.tokens" :key="`${tok.unitId}:${tok.morpheme_index}`">
              <td lang="ja" class="l7-cell-ja">
                <strong>{{ tok.surface }}</strong>
                <div v-if="tok.norm_form && tok.norm_form !== tok.surface" class="l7-cell-sub">
                  规范 {{ tok.norm_form }}
                </div>
              </td>
              <td>
                <div class="l7-cell-pos" :style="{ color: UD_POS_META[tok.identity.ud_pos].color }">
                  {{ formatPosChinese(tok.identity.ud_pos, tok.identity.subkind) }}
                </div>
                <div v-if="tok.identity.evidence.length" class="l7-cell-ev">
                  {{ tok.identity.evidence.map(formatEvidence).join("、") }}
                </div>
              </td>
              <td>
                <div class="l7-cell-sub">
                  {{ tok.morpheme?.pos?.filter(Boolean).slice(0, 2).join("-") || "—" }}
                </div>
                <div v-if="tok.cType || tok.cForm" class="l7-cell-sub">
                  {{ [tok.cType, tok.cForm].filter(Boolean).join(" / ") }}
                </div>
              </td>
              <td class="l7-cell-mono">
                <div>{{ tok.ginza_token_id || "—" }}</div>
                <div v-if="tok.bunsetu_position" class="l7-cell-sub">
                  {{ BUNSETSU_POSITION_LABELS[tok.bunsetu_position] ?? tok.bunsetu_position }}
                  <template v-if="tok.bunsetu_bi_label"> [{{ tok.bunsetu_bi_label }}]</template>
                </div>
              </td>
            </tr>
          </tbody>
        </table>

        <!-- 到 ROOT 的祖先依存链 -->
        <div v-if="focus.bunsetsu && focus.bunsetsuAncestors.length" class="l7-ancestors">
          <span class="l7-subrow__k">到句根路径</span>
          <div class="l7-ancestor-chain">
            <span class="l7-ancestor-node l7-ancestor-node--self" lang="ja">{{ focus.bunsetsu.surface }}</span>
            <template v-for="anc in focus.bunsetsuAncestors" :key="anc.globalKey">
              <span class="l7-arrow">→</span>
              <button
                type="button"
                class="l7-ancestor-node"
                lang="ja"
                @mouseenter="emit('hoverRange', anc.globalRange)"
                @mouseleave="emit('hoverRange', null)"
                @click="emit('focusRange', anc.globalRange)"
              >
                {{ anc.surface }}<small v-if="anc.dep_label === 'ROOT'"> [句根]</small>
              </button>
            </template>
          </div>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
/* 紧凑摘要条 */
.l7-strip {
  display: grid;
  gap: 6px;
  padding: 12px 20px;
  background: #f8f6f2;
  border-bottom: 1px solid #e5e0da;
}
.l7-strip__row,
.l7-strip__rel {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 5px;
}

/* 完整分区 */
.l7-panel {
  flex: 0 0 auto;
  padding: 18px 20px;
  border-bottom: 1px solid #dce1e8;
  background: #ffffff;
  color: var(--text-primary);
  font: 12.5px/1.5 var(--font-ui);
}
.l7-panel__header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-bottom: 12px;
}
.dock-section-title {
  margin: 0;
  color: var(--text-secondary);
  font: 600 13px/1.4 var(--font-ui);
}
.l7-panel__tools {
  display: flex;
  align-items: center;
  gap: 6px;
}
.l7-tool-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 3px 8px;
  border: 1px solid var(--border-color);
  border-radius: 6px;
  background: var(--bg-primary);
  color: var(--text-secondary);
  font-size: 11.5px;
  cursor: pointer;
  white-space: nowrap;
}
.l7-tool-btn:hover {
  border-color: var(--accent-color);
  color: var(--accent-color);
  background: var(--accent-light);
}

.l7-block + .l7-block {
  margin-top: 13px;
  padding-top: 12px;
  border-top: 1px solid #eeeae4;
}
.l7-block__label {
  margin-bottom: 7px;
  color: var(--text-muted);
  font-size: 11px;
  font-weight: 600;
  letter-spacing: 0.02em;
}

.l7-identity-list {
  display: grid;
  gap: 6px;
}
.l7-identity-main {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 5px;
}
.l7-badge {
  display: inline-flex;
  align-items: center;
  padding: 2px 7px;
  border: 1px solid transparent;
  border-radius: 5px;
  font-size: 11.5px;
  font-weight: 600;
  line-height: 1.4;
}
.l7-badge--entity {
  color: #4338ca;
  background: rgba(67, 56, 202, 0.08);
  border-color: rgba(67, 56, 202, 0.25);
}
.l7-badge--fixed {
  color: #be123c;
  background: rgba(190, 18, 60, 0.08);
  border-color: rgba(190, 18, 60, 0.28);
}
.l7-badge--candidate {
  color: #b45309;
  background: rgba(217, 119, 6, 0.11);
  border-color: rgba(217, 119, 6, 0.35);
}
.l7-badge--pred {
  color: #0f766e;
  background: rgba(15, 118, 110, 0.09);
  border-color: rgba(15, 118, 110, 0.26);
}
.l7-badge--root,
.l7-chip--root {
  display: inline-flex;
  align-items: center;
  padding: 1px 6px;
  border-radius: 5px;
  color: #c83e3e;
  background: rgba(200, 62, 62, 0.095);
  border: 1px solid rgba(200, 62, 62, 0.36);
  font-size: 11px;
  font-weight: 600;
}

.l7-subrow {
  display: grid;
  grid-template-columns: 58px minmax(0, 1fr);
  gap: 6px;
  align-items: baseline;
  padding: 4px 6px;
  border-radius: 6px;
  background: #faf8f5;
  font-size: 12px;
}
.l7-subrow--warn {
  background: rgba(217, 119, 6, 0.07);
}
.l7-subrow__k {
  color: var(--text-muted);
  font-size: 11px;
  font-weight: 600;
}
.l7-subrow__v {
  min-width: 0;
  color: var(--text-primary);
  overflow-wrap: anywhere;
}
.l7-inline-tag {
  display: inline-flex;
  padding: 0 5px;
  border: 1px solid transparent;
  border-radius: 4px;
  font-size: 11px;
  font-weight: 600;
}
.l7-arrow {
  margin: 0 4px;
  color: var(--text-muted);
}
.l7-muted {
  color: var(--text-secondary);
}

/* 关系列表 */
.l7-relations {
  display: grid;
  gap: 6px;
}
.l7-rel-pill {
  display: inline-flex;
  align-items: center;
  padding: 2px 7px;
  border: 1px solid var(--border-color);
  border-radius: 999px;
  background: #ffffff;
  font-size: 11.5px;
  cursor: pointer;
}
.l7-rel-pill:hover {
  background: var(--accent-light);
}
.l7-rel-card {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px 7px;
  width: 100%;
  padding: 6px 8px;
  border: 1px solid #e7e3dc;
  border-radius: 7px;
  background: #fcfbfa;
  color: var(--text-primary);
  text-align: left;
  cursor: pointer;
  transition: border-color 120ms ease, background 120ms ease;
}
.l7-rel-card:hover {
  border-color: var(--accent-color);
  background: var(--accent-light);
}
.l7-rel-card--subtle {
  background: #ffffff;
  border-style: dashed;
}
.l7-rel-card__tag {
  flex: 0 0 auto;
  padding: 1px 6px;
  border-radius: 4px;
  font-size: 11px;
  font-weight: 600;
}
.l7-rel-card__tag--mono {
  font-family: ui-monospace, SFMono-Regular, Consolas, monospace;
  color: var(--text-secondary);
  background: var(--bg-secondary);
}
.l7-rel-card__body {
  flex: 1 1 120px;
  min-width: 0;
  font-size: 12.5px;
  overflow-wrap: anywhere;
}
.l7-rel-card__meta {
  color: var(--text-muted);
  font-size: 11px;
}
.l7-marker {
  display: inline-block;
  margin-left: 3px;
  padding: 0 4px;
  border-radius: 4px;
  background: rgba(180, 83, 9, 0.11);
  color: #9a3412;
  font-size: 11.5px;
  font-weight: 600;
}

.l7-incoming {
  margin-top: 2px;
  padding: 7px 8px;
  border-radius: 7px;
  background: #f8f6f2;
}
.l7-incoming__title {
  margin-bottom: 5px;
  color: var(--text-secondary);
  font-size: 11px;
  font-weight: 600;
}
.l7-incoming__list {
  display: flex;
  flex-wrap: wrap;
  gap: 5px;
}
.l7-incoming-chip {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 2px 7px;
  border: 1px solid var(--border-color);
  border-radius: 6px;
  background: #ffffff;
  color: var(--text-primary);
  font-size: 11.5px;
  cursor: pointer;
}
.l7-incoming-chip:hover {
  background: var(--accent-light);
}

/* 层级路径 */
.l7-hierarchy {
  display: grid;
  gap: 5px;
}
.l7-level-row {
  display: grid;
  grid-template-columns: 46px minmax(0, 1fr);
  gap: 8px;
  align-items: start;
  width: 100%;
  padding: 6px 8px;
  border: 1px solid #eae6df;
  border-radius: 7px;
  background: #fcfbfa;
  color: var(--text-primary);
  text-align: left;
  cursor: pointer;
}
.l7-level-row:hover {
  border-color: var(--accent-color);
  background: var(--accent-light);
}
.l7-level-row__tag {
  display: inline-flex;
  justify-content: center;
  padding: 1px 4px;
  border-radius: 4px;
  background: var(--bg-secondary);
  color: var(--text-secondary);
  font-size: 10.5px;
  font-weight: 600;
  white-space: nowrap;
}
.l7-level-row__tag--reconstructed {
  color: #b45309;
  background: rgba(217, 119, 6, 0.14);
}
.l7-level-row__content {
  display: grid;
  gap: 2px;
  min-width: 0;
  font-size: 12.5px;
}
.l7-ellipsis {
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
  font-family: var(--font-ja);
}
.l7-clause-segs {
  font-family: var(--font-ja);
  overflow-wrap: anywhere;
}
.l7-seg-gap {
  margin: 0 4px;
  color: #b45309;
  font-weight: 700;
}
.l7-bunsetsu-split {
  display: inline-flex;
  flex-wrap: wrap;
  gap: 2px;
  font-family: var(--font-ja);
}
.l7-bunsetsu-head {
  color: var(--text-primary);
}
.l7-bunsetsu-att {
  padding: 0 4px;
  border-radius: 3px;
  background: rgba(180, 83, 9, 0.1);
  color: #9a3412;
}
.l7-mini-note {
  color: var(--text-muted);
  font-size: 11px;
}

/* 工程明细折叠区 */
.l7-tech {
  margin-top: 12px;
  padding-top: 10px;
  border-top: 1px solid #eeeae4;
}
.l7-tech__toggle {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 2px 0;
  border: 0;
  background: transparent;
  color: var(--text-secondary);
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
}
.l7-tech__toggle:hover {
  color: var(--accent-color);
}
.l7-tech__body {
  margin-top: 8px;
  display: grid;
  gap: 10px;
}
.l7-token-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 11px;
}
.l7-token-table th,
.l7-token-table td {
  padding: 5px 5px;
  border-bottom: 1px solid #ece8e1;
  text-align: left;
  vertical-align: top;
}
.l7-token-table th {
  color: var(--text-muted);
  font-weight: 600;
  background: #faf8f5;
}
.l7-cell-ja {
  font-family: var(--font-ja);
  white-space: nowrap;
}
.l7-cell-pos {
  font-weight: 600;
}
.l7-cell-sub {
  color: var(--text-muted);
  font-size: 10.5px;
  font-weight: 400;
}
.l7-cell-ev {
  margin-top: 2px;
  color: var(--text-secondary);
  font-size: 10.5px;
}
.l7-cell-mono {
  font-family: ui-monospace, SFMono-Regular, Consolas, monospace;
  font-size: 10.5px;
}

.l7-ancestors {
  display: grid;
  gap: 5px;
}
.l7-ancestor-chain {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px;
}
.l7-ancestor-node {
  padding: 2px 6px;
  border: 1px solid var(--border-color);
  border-radius: 5px;
  background: #ffffff;
  color: var(--text-primary);
  font-size: 11.5px;
  cursor: pointer;
}
.l7-ancestor-node:hover {
  border-color: var(--accent-color);
  color: var(--accent-color);
}
.l7-ancestor-node--self {
  border-color: var(--accent-color);
  background: var(--accent-light);
  color: var(--accent-color);
  font-weight: 600;
  cursor: default;
}
</style>
