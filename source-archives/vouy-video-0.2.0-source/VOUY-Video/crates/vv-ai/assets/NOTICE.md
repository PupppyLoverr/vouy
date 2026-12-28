# Third party models and data

Everything here runs on the user's computer. The files were made smaller with `prepare_models.py`, `prepare_language.py`
and `prepare_words.py`: weights are stored as 16-bit floats, or as 8-bit numbers in the language finder, and unused parts are gone. The
way the models work is unchanged.

## In this folder, part of the app

| File | What it does | From | Licence |
| --- | --- | --- | --- |
| `silero-vad.onnx` | Finds speech | [Silero VAD](https://github.com/snakers4/silero-vad), 16 kHz | MIT, Copyright (c) 2020-present Silero Team |
| `language.onnx.tight` | Finds which language is spoken | [OpenAI Whisper](https://github.com/openai/whisper) tiny, exported by [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) (Apache-2.0), cut down by `prepare_language.py` | MIT, Copyright (c) 2022 OpenAI |
| `yunet.onnx` | Finds faces | [YuNet](https://github.com/ShiqiYu/libfacedetection) (2023-03), from the [OpenCV Zoo](https://github.com/opencv/opencv_zoo) | MIT, Copyright (c) 2020 Shiqi Yu |
| `gtcrn.onnx` | Removes noise from speech | [GTCRN](https://github.com/Xiaobin-Rong/gtcrn) | MIT, Copyright (c) 2024 Rong Xiaobin |
| `u2netp.onnx` | Cuts out the subject | [U-2-Net](https://github.com/xuebinqin/U-2-Net) | Apache-2.0, by Xuebin Qin and others |
| `words.bz2` | Pronunciation of 124,926 words | [CMUdict](https://github.com/cmusphinx/cmudict) | BSD, text below |
| `letters.bz2` | Pronunciation rules for other words | Learned from CMUdict by `prepare_words.py` | BSD, text below |

## In `test`, only used by the tests

`speech.ulaw` is from President Kennedy's inaugural address of 1961, a work of the United States Government in the public domain.
`two-faces.png` is a picture from the [Intel IoT DevKit sample videos](https://github.com/intel-iot-devkit/sample-videos), CC BY 4.0,
made smaller.

## Downloaded when the user asks for them

These are not in this folder and not in the app.

| Model | From | Licence |
| --- | --- | --- |
| Whisper tiny.en, base.en, base, large-v3-turbo | [OpenAI Whisper](https://github.com/openai/whisper), exported by [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) | MIT, Copyright (c) 2022 OpenAI. Export: Apache-2.0 |
| Kokoro v0.19 | [Kokoro](https://github.com/hexgrad/kokoro) | Apache-2.0 |
| Kitten nano v0.1 | [KittenTTS](https://github.com/KittenML/KittenTTS) | Apache-2.0 |
| Piper LJSpeech | [Piper](https://github.com/rhasspy/piper) | MIT, trained on the public domain [LJ Speech](https://keithito.com/LJ-Speech-Dataset/) recordings |

The voice archives also hold data of espeak-ng, which is under the GPL. The app does not unpack or use it.

## MIT licence

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the
"Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish,
distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to
the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR
ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH
THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

## Apache licence 2.0

The full text is at <https://www.apache.org/licenses/LICENSE-2.0>.

## CMUdict licence

Copyright (C) 1993-2015 Carnegie Mellon University. All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions
are met:

1. Redistributions of source code must retain the above copyright
   notice, this list of conditions and the following disclaimer.
   The contents of this file are deemed to be source code.

2. Redistributions in binary form must reproduce the above copyright
   notice, this list of conditions and the following disclaimer in
   the documentation and/or other materials provided with the
   distribution.

This work was supported in part by funding from the Defense Advanced
Research Projects Agency, the Office of Naval Research and the National
Science Foundation of the United States of America, and by member
companies of the Carnegie Mellon Sphinx Speech Consortium. We acknowledge
the contributions of many volunteers to the expansion and improvement of
this dictionary.

THIS SOFTWARE IS PROVIDED BY CARNEGIE MELLON UNIVERSITY ``AS IS'' AND
ANY EXPRESSED OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO,
THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR
PURPOSE ARE DISCLAIMED.  IN NO EVENT SHALL CARNEGIE MELLON UNIVERSITY
NOR ITS EMPLOYEES BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
