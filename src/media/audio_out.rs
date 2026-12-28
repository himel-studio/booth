use anyhow::{Result, anyhow};
use std::collections::VecDeque;
use windows::Win32::Media::Audio::{
    CALLBACK_NULL, HWAVEOUT, WAVE_FORMAT_PCM, WAVE_MAPPER, WAVEFORMATEX, WAVEHDR, WHDR_DONE,
    waveOutClose, waveOutOpen, waveOutPrepareHeader, waveOutReset, waveOutUnprepareHeader,
    waveOutWrite,
};

struct QueuedBuffer {
    header: Box<WAVEHDR>,
    _data: Box<[u8]>,
}

pub struct WaveAudioOutput {
    handle: HWAVEOUT,
    queued: VecDeque<QueuedBuffer>,
}

impl WaveAudioOutput {
    pub fn open(sample_rate: u32, channels: u16, bits_per_sample: u16) -> Result<Self> {
        let block_align = channels * (bits_per_sample / 8);
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: channels,
            nSamplesPerSec: sample_rate,
            nAvgBytesPerSec: sample_rate * (block_align as u32),
            nBlockAlign: block_align,
            wBitsPerSample: bits_per_sample,
            cbSize: 0,
        };
        let mut handle = HWAVEOUT::default();
        let res = unsafe {
            waveOutOpen(
                Some(&mut handle),
                WAVE_MAPPER,
                &format,
                None,
                None,
                CALLBACK_NULL,
            )
        };
        if res != 0 {
            return Err(anyhow!("waveOutOpen failed with code {res}"));
        }
        Ok(Self {
            handle,
            queued: VecDeque::new(),
        })
    }

    pub fn write_pcm(&mut self, pcm: Vec<u8>) {
        self.reclaim_done();
        if pcm.is_empty() {
            return;
        }
        let mut data = pcm.into_boxed_slice();
        let mut header = Box::new(WAVEHDR {
            lpData: windows::core::PSTR(data.as_mut_ptr()),
            dwBufferLength: data.len() as u32,
            ..Default::default()
        });
        unsafe {
            let prep = waveOutPrepareHeader(
                self.handle,
                header.as_mut(),
                std::mem::size_of::<WAVEHDR>() as u32,
            );
            if prep != 0 {
                return;
            }
            let wr = waveOutWrite(
                self.handle,
                header.as_mut(),
                std::mem::size_of::<WAVEHDR>() as u32,
            );
            if wr != 0 {
                let _ = waveOutUnprepareHeader(
                    self.handle,
                    header.as_mut(),
                    std::mem::size_of::<WAVEHDR>() as u32,
                );
                return;
            }
        }
        self.queued.push_back(QueuedBuffer {
            header,
            _data: data,
        });
    }

    pub fn reset(&mut self) {
        unsafe {
            let _ = waveOutReset(self.handle);
        }
        while let Some(mut item) = self.queued.pop_front() {
            unsafe {
                let _ = waveOutUnprepareHeader(
                    self.handle,
                    item.header.as_mut(),
                    std::mem::size_of::<WAVEHDR>() as u32,
                );
            }
        }
    }

    fn reclaim_done(&mut self) {
        while let Some(front) = self.queued.front() {
            if (front.header.dwFlags & WHDR_DONE) == 0 {
                break;
            }
            if let Some(mut item) = self.queued.pop_front() {
                unsafe {
                    let _ = waveOutUnprepareHeader(
                        self.handle,
                        item.header.as_mut(),
                        std::mem::size_of::<WAVEHDR>() as u32,
                    );
                }
            }
        }
    }
}

impl Drop for WaveAudioOutput {
    fn drop(&mut self) {
        self.reset();
        unsafe {
            let _ = waveOutClose(self.handle);
        }
    }
}
