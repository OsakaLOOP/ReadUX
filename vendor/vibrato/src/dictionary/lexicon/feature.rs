use bincode::{
    de::{read::Reader, Decoder},
    enc::Encoder,
    error::{DecodeError, EncodeError},
    Decode, Encode,
};

/// 扁平化存储全部词条特征字符串（单次连续内存 + 偏移数组），
/// 与原 `Vec<String>` 的 bincode 线格式 100% 兼容，将 ~87 万次堆分配缩减为 2 次。
#[derive(Default)]
pub struct WordFeatures {
    data: String,
    offsets: Vec<u32>,
}

impl WordFeatures {
    pub fn new<I, S>(features: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let iter = features.into_iter();
        let (lower, _) = iter.size_hint();
        let mut data = String::with_capacity(lower.saturating_mul(64));
        let mut offsets = Vec::with_capacity(lower + 1);
        offsets.push(0);
        for s in iter {
            data.push_str(s.as_ref());
            offsets.push(u32::try_from(data.len()).expect("WordFeatures exceeds 4 GiB"));
        }
        Self { data, offsets }
    }

    #[inline(always)]
    pub fn get(&self, word_id: usize) -> &str {
        let start = self.offsets[word_id] as usize;
        let end = self.offsets[word_id + 1] as usize;
        &self.data[start..end]
    }
}

impl Encode for WordFeatures {
    fn encode<E: Encoder>(&self, encoder: &mut E) -> Result<(), EncodeError> {
        let count = self.offsets.len().saturating_sub(1);
        Encode::encode(&count, encoder)?;
        for i in 0..count {
            Encode::encode(&self.get(i), encoder)?;
        }
        Ok(())
    }
}

impl<Context> Decode<Context> for WordFeatures {
    fn decode<D: Decoder>(decoder: &mut D) -> Result<Self, DecodeError> {
        let count = usize::decode(decoder)?;
        let mut offsets = Vec::with_capacity(count.saturating_add(1));
        offsets.push(0u32);
        // 避免畸形输入预分配过大内存，按合理上限初始化后动态增长。
        let initial_bytes = count.min(2_000_000).saturating_mul(96);
        let mut bytes = Vec::with_capacity(initial_bytes);
        for _ in 0..count {
            let len = usize::decode(decoder)?;
            let start = bytes.len();
            let end = start
                .checked_add(len)
                .ok_or(DecodeError::Other("WordFeatures length overflow"))?;
            bytes.resize(end, 0);
            decoder.reader().read(&mut bytes[start..end])?;
            let off = u32::try_from(end)
                .map_err(|_| DecodeError::Other("WordFeatures exceeds u32::MAX bytes"))?;
            offsets.push(off);
        }
        let data = String::from_utf8(bytes).map_err(|e| DecodeError::Utf8 {
            inner: e.utf8_error(),
        })?;
        Ok(Self { data, offsets })
    }
}
bincode::impl_borrow_decode!(WordFeatures);
