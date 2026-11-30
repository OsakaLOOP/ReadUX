export type ReaderRowKind = "text" | "image";

export interface ReaderRowEstimateInput {
  kind: ReaderRowKind;
  heading: boolean;
  viewportHeight: number;
  fontSize: number;
  lineHeight: number;
  contentWidth: number;
  text?: string;
  paragraphGap?: number;
  /** L7 叠加层上下留白与展开语法结构图带来的附加行高。 */
  extraHeight?: number;
  imageWidth?: number;
  imageHeight?: number;
  imageLayout?: "single" | "pair" | "symbols";
  hasCaption?: boolean;
}

export interface ReaderRowMeasurementInput {
  kind: ReaderRowKind;
  imageState?: string;
  cachedSize?: number;
  estimatedSize: number;
  observedSize?: number;
  elementSize: number;
}

/** 消除高 DPI 缩放下 0.05px 以内浮点误差引起的 1px 测量抖动，同时防止非整数高度侵入下一行。 */
export function normalizeMeasuredRowSize(rawHeight: number): number {
  if (!Number.isFinite(rawHeight) || rawHeight <= 0) return 0;
  const rounded = Math.round(rawHeight);
  return Math.abs(rawHeight - rounded) <= 0.05 ? rounded : Math.ceil(rawHeight);
}

/** 与 CSS .reader-row__body 宽度规则保持一致，避免宽屏下按全宽估算行数导致偏差。 */
export function effectiveReaderContentWidth(
  appearanceContentWidth: number,
  viewportWidth: number,
  scrollClientWidth?: number,
): number {
  const paddingX = viewportWidth <= 700 ? 32 : 48;
  const availableScrollWidth = Math.max(0, (scrollClientWidth ?? viewportWidth) - paddingX);
  if (viewportWidth >= 961) {
    const sidePanelWidth = Math.min(400, Math.max(340, viewportWidth * 0.32));
    return Math.min(
      appearanceContentWidth,
      availableScrollWidth,
      Math.max(0, viewportWidth - sidePanelWidth - 64),
    );
  }
  return Math.min(appearanceContentWidth, availableScrollWidth);
}

export function estimateReaderRow(input: ReaderRowEstimateInput): number {
  if (input.kind === "image") {
    if (input.imageLayout === "symbols") {
      return Math.round(input.fontSize * 1.4 + 8);
    }
    if (input.imageWidth && input.imageHeight) {
      const heightLimit = Math.min(input.viewportHeight * 0.76, 900);
      const scale = Math.min(1, input.contentWidth / input.imageWidth, heightLimit / input.imageHeight);
      return Math.round(input.imageHeight * scale + 20 + (input.hasCaption ? 25 : 0));
    }
    return Math.round(Math.min(760, Math.max(420, input.viewportHeight * 0.72)));
  }
  const fontSize = input.fontSize * (input.heading ? 1.25 : 1);
  const columns = Math.max(1, Math.floor(input.contentWidth / fontSize));
  const lines = input.text === undefined ? 2 : input.text.split("\n")
    .reduce((total, line) => total + Math.max(1, Math.ceil(Array.from(line).length / columns)), 0);
  return Math.round(
    fontSize * input.lineHeight * lines
    + (input.paragraphGap ?? 0)
    + (input.heading ? 52 : 0)
    + Math.max(0, input.extraHeight ?? 0),
  );
}

/** 图片解码完成前保留已有尺寸或估算值，不能用接近 0 的占位 DOM 覆盖缓存。 */
export function resolveReaderRowMeasurement(input: ReaderRowMeasurementInput): number {
  if (input.kind === "image" && input.imageState === "loading") {
    return input.cachedSize ?? input.estimatedSize;
  }
  // 虚拟行使用绝对定位；向下取整不足 1px 也可能让下一行侵入当前行的下沿。
  return normalizeMeasuredRowSize(input.observedSize ?? input.elementSize);
}
