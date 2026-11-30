import { invoke } from '@tauri-apps/api/core';
import { isStaticTestMode, isWebWasmMode } from './runtime';
import { staticReaderRequest } from './staticLibrary';
import { webReaderRequest } from './webWasmDriver';

export async function readerRequest<T>(command: string, payload: Record<string, unknown> = {}): Promise<T> {
  if (isWebWasmMode) return webReaderRequest(command, payload) as Promise<T>;
  if (isStaticTestMode) return staticReaderRequest(command, payload) as Promise<T>;
  return invoke<T>(command, payload);
}
