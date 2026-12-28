# Generative media providers and MCP connections

Research date: 2026-12-23. Fish Audio, ElevenLabs, Higgsfield and the MCP list were read again on 2026-12-25. Audience: the person writing the provider adapters and the MCP client manager.

## How to read the flags

Every fact carries one of three flags.

| Flag | Meaning |
|---|---|
| **[SDK]** | Verified. Read directly in the source of the vendor's own published SDK package (PyPI) on the research date. |
| **[DOC-S]** | Stated on the vendor's or authority's own page, but seen only through a web search extract. The page itself was not opened, because this session's network blocks those hosts. Recheck before release. |
| **[UNVERIFIED]** | Not confirmed from a primary source, or sources conflict. Do not hard-code without checking. |

No live API call was made. No key was available. Every JSON example is built from the named fields. IDs, URLs and prompts in the examples are placeholders.

SDK versions read: `runwayml` 5.32.0, `higgsfield-client` 0.2.0, `luma-agents` 0.5.0, `openai` 3.76.1, `elevenlabs` 2.86.0, `google-genai` 3.12.0, `fal-client` 1.1.1, `replicate` 1.0.7 (this one dates from May 2025), `fish-audio-sdk` 1.23.0 (read 2026-12-25). On that day `elevenlabs` and `higgsfield-client` still had the versions named here.

Nobody has tried any of this with a real account. The adapters were run against a stand-in that answers in the shapes below.

## Things that changed and will break old code

1. OpenAI's Sora video API is gone. It shut down on 2026-09-24. There is no one-to-one replacement. [DOC-S] https://developers.openai.com/api/docs/deprecations
2. All OpenAI Speech API models (`tts-1`, `tts-1-hd`, `gpt-4o-mini-tts`) shut down on 2027-01-06, two weeks after this research. [SDK]
3. Veo is gone from the Gemini API. Veo 3.1 preview was shut down there on 2026-10-22. The replacement is `gemini-omni-1.2-flash` on a different endpoint. [DOC-S] https://ai.google.dev/gemini-api/docs/deprecations
4. Stability's hosted video API was discontinued on 2025-07-24. Stability is images and audio only. [DOC-S] https://kb.stability.ai/knowledge-base/how-to-access-stable-video-diffusion
5. Luma has a new API host and shape (`agents.lumalabs.ai`). The old Dream Machine docs point to it. [DOC-S] https://docs.lumalabs.ai/docs/video-generation.md
6. Kling has a new API shape (`/text-to-video/kling-4.0`, `/tasks`) with Bearer keys. The old `/v1/videos/*` shape uses different field names and a different success word. [DOC-S]
7. fal's MCP URL changed. The old `https://mcp.fal.ai/mcp` with a Bearer key now fails with 401. [DOC-S]
8. ElevenLabs' local MCP server is deprecated and its repository archived. Use the hosted one. [DOC-S]

## Summary table

| Provider | Base URL | Auth header | Create | Poll | Success state | Official remote MCP |
|---|---|---|---|---|---|---|
| Runway | `https://api.dev.runwayml.com` | `Authorization: Bearer` plus `X-Runway-Version: 2024-11-06` | `POST /v1/text_to_video` and others | `GET /v1/tasks/{id}` | `SUCCEEDED` | Yes, `https://mcp.runwayml.com/mcp`, OAuth |
| Higgsfield | `https://api.higgsfield.ai` | `Authorization: Key ID:SECRET` | `POST /{model-path}` | `GET /requests/{id}/status` | `completed` | Yes, `https://mcp.higgsfield.ai/mcp`, OAuth |
| Luma | `https://agents.lumalabs.ai/v1` | `Authorization: Bearer` | `POST /generations` | `GET /generations/{id}` | `completed` | Yes, `https://agents.lumalabs.ai/mcp`, OAuth or key |
| Kling | `https://api-singapore.klingai.com` | `Authorization: Bearer` | `POST /text-to-video/kling-4.0` | `GET /tasks?task_ids=` | `succeeded` | Yes, `https://kling.ai/mcp`, OAuth |
| Google | `https://generativelanguage.googleapis.com` | `x-goog-api-key` | `POST /v1beta/interactions` | `GET /v1beta/interactions/{id}` | `completed` | None found for media |
| OpenAI | `https://api.openai.com/v1` | `Authorization: Bearer` | `POST /images/generations`, `POST /audio/speech` | none, synchronous | HTTP 200 | Docs only, `https://developers.openai.com/mcp` |
| ElevenLabs | `https://api.elevenlabs.io` | `xi-api-key` | `POST /v1/text-to-speech/{voice_id}` and others | none for audio, `GET /v1/flows/video/{id}` and `/v1/flows/image/{id}` for video and pictures | HTTP 200, or `completed` | Yes, `https://api.elevenlabs.io/v1/mcp`, OAuth |
| Fish Audio | `https://api.fish.audio` | `Authorization: Bearer` | `POST /v1/tts`, `POST /v1/asr` | none, synchronous | HTTP 200 | Yes, `https://api.fish.audio/mcp`, OAuth |
| fal | `https://queue.fal.run` | `Authorization: Key` | `POST /{endpoint-id}` | `status_url` from the reply | `COMPLETED` (also used for failures) | Yes, `https://mcp.fal.ai/mcp-relay`, OAuth or key |
| Replicate | `https://api.replicate.com` | `Authorization: Bearer` | `POST /v1/models/{owner}/{name}/predictions` | `GET /v1/predictions/{id}` | `succeeded` | Yes, `https://mcp.replicate.com/sse`, web login |
| Stability | `https://api.stability.ai` | `Authorization` | `POST /v2beta/stable-image/generate/ultra` | none for images, `GET /v2beta/audio/results/{id}` for audio | HTTP 200 | None found |

Flags for each cell are in the provider sections.

## Suggested adapter contract

This is a design suggestion, not a provider fact.

- Split adapters in two kinds: `Job` (create, poll, download) and `Direct` (one call returns bytes or base64).
- Normalise states to `Queued`, `Running`, `Succeeded`, `Failed`, `Cancelled`. Keep the raw state and raw reply for debugging.
- Treat an unknown state as still running, up to a hard time limit. Do not crash on it. The generated SDKs from Google and ElevenLabs also accept unknown enum values. [SDK]
- Download every result at once and store it in the project. All providers expire result URLs. Known limits are in each section.
- Never retry a create call blindly after a timeout. It can charge twice. Higgsfield documents this and accepts an `Idempotency-Key` header in some examples. [DOC-S]
- Make base URL and model id editable data, not code. Model ids changed several times in 2026.
- Do not show prices from this file. No price here was checked for product use.
- Keys go in the operating system keychain. Never write them in a project file or a log.

## Runway

Source: `runwayml` 5.32.0 on PyPI, `_client.py`, `types/`, `resources/`. Docs: https://docs.dev.runwayml.com/api.md

| Fact | Value | Flag |
|---|---|---|
| Base URL | `https://api.dev.runwayml.com` | [SDK] |
| Auth | `Authorization: Bearer {key}` | [SDK] |
| Required version header | `X-Runway-Version: 2024-11-06` | [SDK] |
| Create | `POST /v1/text_to_video`, `/v1/image_to_video`, `/v1/video_to_video`, `/v1/text_to_image`, `/v1/text_to_speech`, `/v1/sound_effect`, `/v1/text_to_music`, `/v1/video_upscale`, `/v1/voice_dubbing`, `/v1/voice_isolation` | [SDK] |
| Poll | `GET /v1/tasks/{id}` | [SDK] |
| Cancel or delete | `DELETE /v1/tasks/{id}` | [SDK] |
| States | `PENDING`, `THROTTLED`, `RUNNING`, `SUCCEEDED`, `FAILED`, `CANCELLED` | [SDK] |
| Output | `output`: array of URL strings. They expire within 24 to 48 hours. Fetching the task again gives fresh URLs. | [SDK] |
| Poll rate | Not more than once every 5 seconds per task | [DOC-S] |
| Upload | `POST /v1/uploads` with `{"filename","type":"ephemeral"}`. Reply has `uploadUrl`, `fields`, `runwayUri`. Then a multipart POST to `uploadUrl` with all `fields` and `file`. Use `runwayUri` as the input. | [SDK] |
| Data URI input limit | 5 MB | [SDK] |

Video model ids in the SDK for `text_to_video` include: `gen4.5`, `veo3.1`, `veo3.1_fast`, `kling_4`, `kling_4_flash`, `kling3.0_pro`, `kling3.0_standard`, `seedance2`, `seedance2_5`, `hailuo3`, `wan3`, `gemini_omni_flash_1.2`, `grok_imagine_1_5`. `image_to_video` adds `gen4_turbo`. `video_to_video` includes `aleph2`. [SDK]

Speech model ids: `eleven_v4`, `eleven_v4_turbo`, `eleven_v3`, `eleven_multilingual_v2`, `gemini_3.8_flash_tts`, `gemini_3.8_flash_lite_tts`, `seed_audio`. Sound effects: `eleven_text_to_sound_v2`, `mirelo_sfx_2_0`, `seed_audio`. Music: `eleven_music_v2_5`. [SDK]

`gen4.5` text to video needs `promptText` (up to 1000 UTF-16 code units), `ratio` (`1280:720` or `720:1280`) and `duration` (integer 2 to 10). Image to video also needs `promptImage` and allows more ratios: `1104:832`, `960:960`, `832:1104`, `1584:672`. Fields differ per model, so keep a schema per model. [SDK]

`gen4.5` also takes `outputFormat`. Values include `mp4`, `prores`, `png_sequence` and several HDR formats. Formats other than mp4 cost extra credits. ProRes output is useful for an editor. [SDK]

```http
POST /v1/image_to_video HTTP/1.1
Host: api.dev.runwayml.com
Authorization: Bearer RUNWAY_KEY
X-Runway-Version: 2024-11-06
Content-Type: application/json

{
  "model": "gen4.5",
  "promptText": "A slow dolly in on a lighthouse at dusk",
  "promptImage": [{ "uri": "https://example.com/frame.png", "position": "first" }],
  "ratio": "1280:720",
  "duration": 5,
  "seed": 42
}
```

```json
{ "id": "TASK_ID", "estimatedCost": { "credits": 0 } }
```

```json
{
  "id": "TASK_ID",
  "status": "SUCCEEDED",
  "createdAt": "2026-12-23T10:00:00Z",
  "cost": { "credits": 0 },
  "output": ["https://.../video.mp4"]
}
```

A running task has `progress` (number) and `estimatedCost`. A failed task has `failure` (text) and may have `failureCode`. [SDK]

MCP:

- `https://mcp.runwayml.com/mcp` generates media. OAuth with a Runway account. No API key. It uses the user's plan credits. [DOC-S] https://help.runwayml.com/hc/en-us/articles/51931843164691-Connecting-to-Runway-MCP
- `https://dev.runwayml.com/mcp` manages the developer account. It does not make media. OAuth. [DOC-S] https://docs.dev.runwayml.com/guides/mcp/
- `runwayml/runway-api-mcp-server` on GitHub is a local stdio server that uses an API key. [DOC-S]
- Do not confuse this with `docs.runway.team` and `docs.runway.com`. Their relation to Runway the video company was not confirmed. [UNVERIFIED]

Attribution: Runway asks API apps to show "Powered by Runway" with a link in the interface. [DOC-S] https://docs.dev.runwayml.com/usage/attribution/

## Higgsfield

Source: `higgsfield-client` 0.2.0 on PyPI. Docs: https://docs.higgsfield.ai/docs

| Fact | Value | Flag |
|---|---|---|
| Base URL | `https://api.higgsfield.ai` | [SDK] |
| Older host | `https://platform.higgsfield.ai` still appears in some examples | [DOC-S] |
| Auth | `Authorization: Key {key_id}:{key_secret}`. Not Bearer. | [SDK] |
| Create | `POST /{model-path}`. The path is the model id. The body is the model's own input object. | [SDK] |
| Create reply | `request_id`, `status_url`, `cancel_url`, `status` | [SDK] for the first three, [DOC-S] for `status` |
| Poll | `GET /requests/{request_id}/status` | [SDK] |
| Cancel | `POST /requests/{request_id}/cancel` | [SDK] |
| States | `queued`, `in_progress`, `completed`, `failed`, `nsfw`, `canceled` | [SDK] |
| Output | The same status reply holds the media: `images[].url` or `video.url` | [SDK] for images, [DOC-S] for video |
| Webhook | Query parameter `?hf_webhook={url}` on create | [SDK] |
| Webhook signing | Standard Webhooks headers `webhook-id`, `webhook-timestamp`, `webhook-signature`. Secret starts with `whsec_`. | [DOC-S] |
| Upload | `POST /files/generate-upload-url` with `{"content_type"}`. Reply has `public_url`, `upload_url`, `upload_headers`. PUT the bytes to `upload_url` without the API auth header. | [SDK] |
| Result URL lifetime | Not found | [UNVERIFIED] |

Fields of the models that the adapter knows, read 2026-12-25. For any other model it sends only the prompt, the picture, a length that was asked for, and the extra settings.

| Model | Fields | Flag and source |
|---|---|---|
| `kling-video/v3.0/std/image-to-video`, `.../pro/...` | `image_url`, `last_image_url`, `duration` 3 to 15 | [DOC-S] https://docs.higgsfield.ai/docs/models/kling-3/standard-image-to-video |
| `kling-video/v3.0/std/text-to-video`, `.../pro/...` | `duration` 3 to 15, `aspect_ratio` 16:9, 9:16, 1:1 | [DOC-S] https://open.higgsfield.ai/models/kling-video/v3.0/std/text-to-video/api-reference |
| `bytedance/seedance-2.0/image-to-video` | `image_url`, `end_image_url`, `duration` 4 to 15, `resolution` 480p, 720p, 1080p, 4k | [DOC-S] https://open.higgsfield.ai/models/bytedance/seedance-2.0/image-to-video/api-reference |
| `bytedance/seedance-2.0/text-to-video` | The same without pictures, and `aspect_ratio` | [DOC-S] https://open.higgsfield.ai/models/bytedance/seedance-2.0/text-to-video/playground . The list of shapes comes from Higgsfield's own command line tool, which may differ from the API. [UNVERIFIED] |
| `higgsfield-ai/soul/v2/standard` | `aspect_ratio`, `resolution` 720p or 1080p, `batch_size` 1 or 4 | [DOC-S] https://open.higgsfield.ai/models/higgsfield-ai/soul/v2/standard/api-reference |
| `bytedance/seedream/v4/text-to-image` | `resolution` 2K, `aspect_ratio` 16:9 in the readme | [SDK]. Other shapes: [UNVERIFIED] |

A cancel works only until the work starts. [SDK]

```http
POST /kling-video/v3.0/std/image-to-video HTTP/1.1
Host: api.higgsfield.ai
Authorization: Key KEY_ID:KEY_SECRET
Content-Type: application/json

{
  "prompt": "The camera circles the car",
  "image_url": "https://example.com/car.png",
  "duration": 5
}
```

```json
{
  "status": "queued",
  "request_id": "REQUEST_ID",
  "status_url": "https://api.higgsfield.ai/requests/REQUEST_ID/status",
  "cancel_url": "https://api.higgsfield.ai/requests/REQUEST_ID/cancel"
}
```

```json
{ "status": "completed", "request_id": "REQUEST_ID", "video": { "url": "https://.../out.mp4" } }
```

Body fields for this model (`prompt`, `image_url`, `duration` 3 to 15) are [DOC-S]: https://docs.higgsfield.ai/docs/models/kling-3/standard-image-to-video

One quick-start page says to paste the full key with no added prefix. The SDK adds `Key `. Follow the SDK. [DOC-S]

MCP: `https://mcp.higgsfield.ai/mcp`, OAuth, needs a paid Higgsfield plan and spends plan credits. Separate from the API account. [DOC-S] https://higgsfield.ai/creator-hub/help-center/integrations/how-do-i-connect-higgsfield-to-ai-agent . Tool names were not confirmed. [UNVERIFIED]

## Luma

Source: `luma-agents` 0.5.0 on PyPI. Docs: https://docs.agents.lumalabs.ai/

The older `lumaai` package (1.21.0) targets the older Dream Machine API. Use the new one.

| Fact | Value | Flag |
|---|---|---|
| Base URL | `https://agents.lumalabs.ai/v1` | [SDK] |
| Auth | `Authorization: Bearer {LUMA_AGENTS_API_KEY}` | [SDK] |
| Create | `POST /generations` | [SDK] |
| Poll | `GET /generations/{generation_id}` | [SDK] |
| States | `queued`, `processing`, `completed`, `failed` | [SDK] |
| Models | `ray-3.2` (video), `uni-1` and `uni-1-max` (image) | [SDK] |
| `type` | `image`, `image_edit`, `video`, `video_edit`, `video_reframe`, `layering` | [SDK] |
| Output | `output[]` with `type` and `url`. The URL is presigned and lasts 1 hour. | [SDK] |
| Fresh URL | Calling GET again mints a new URL | [DOC-S] |
| Failure | `failure_code`, `failure_reason`. Codes include `content_moderated`, `budget_exhausted`, `rate_limited`, `invalid_request`. | [SDK] |
| Upload | `POST /files` with `mime_type`, `size_bytes`. PUT to the presigned URL. Then `POST /files/{id}/complete`. Use `file_id` once state is `ready`. | [SDK] |

`video` options: `resolution` (`360p`, `540p`, `720p`, `1080p`), `duration` (`5s` or `10s`), `start_frame`, `end_frame`, `keyframes` with `keyframe_indexes`, `loop`, `hdr`, `exr_export` (needs `hdr`). `loop` does not work with 10s or HDR. Media references take exactly one of `url`, `data`, `generation_id`, `file_id`. [SDK]

`aspect_ratio` values: `3:1 2:1 21:9 16:9 4:3 3:2 1:1 3:4 2:3 9:16 1:2 1:3`. The server checks which ones each model allows. [SDK]

```http
POST /v1/generations HTTP/1.1
Host: agents.lumalabs.ai
Authorization: Bearer LUMA_AGENTS_API_KEY
Content-Type: application/json

{
  "model": "ray-3.2",
  "type": "video",
  "prompt": "Waves break on black sand",
  "aspect_ratio": "16:9",
  "video": {
    "resolution": "1080p",
    "duration": "5s",
    "start_frame": { "url": "https://example.com/start.png" }
  }
}
```

```json
{
  "id": "GENERATION_ID",
  "type": "video",
  "model": "ray-3.2",
  "state": "completed",
  "created_at": "2026-12-23T10:00:00Z",
  "output": [{ "type": "video", "url": "https://.../out.mp4" }]
}
```

`video_edit` changes an existing clip of up to 18 seconds. `strength` runs from `adhere_1` to `reimagine_3`. This suits a timeline "edit this clip" action. [SDK]

MCP: `https://agents.lumalabs.ai/mcp`. OAuth, or an API key in an Authorization header. [DOC-S] https://docs.agents.lumalabs.ai/mcp/connect/

## Kling

No official SDK was read. Every fact here is from official pages through search extracts. Docs: https://kling.ai/document-api/api/video/4-0/text-to-video and https://kling.ai/document-api/api/usage-guide/kling-4-0

| Fact | Value | Flag |
|---|---|---|
| Base URL, global | `https://api-singapore.klingai.com` | [DOC-S] |
| Base URL, China | A Beijing host exists. Exact name not confirmed. | [UNVERIFIED] |
| Auth | `Authorization: Bearer {KLING_API_KEY}` | [DOC-S] |
| Old JWT signing with access key and secret key | Not needed in the new examples. Whether old keys still work was not confirmed. | [UNVERIFIED] |
| Create | `POST /text-to-video/kling-4.0`, `POST /image-to-video/kling-4.0`, `POST /omni-video/kling-4.0`. Also `kling-4.0-flash` and `kling-3.0`. | [DOC-S] |
| Poll | `GET /tasks?task_ids={id}`. Comma separated for several. Use `task_ids` or `external_task_ids`, not both. | [DOC-S] |
| Listing | One extract also describes `POST /tasks` with a cursor | [UNVERIFIED] |
| Task states | `submitted`, `processing`, `succeeded`, `failed` | [DOC-S] |
| Output | `outputs[]` with `type`, `id`, `url`, `watermark_url`, `duration` (string, seconds) | [DOC-S] |
| Retention | 30 days | [DOC-S] |

```http
POST /text-to-video/kling-4.0 HTTP/1.1
Host: api-singapore.klingai.com
Authorization: Bearer KLING_API_KEY
Content-Type: application/json

{
  "prompt": "A paper boat drifts down a rainy street",
  "settings": { "duration": 5, "resolution": "1080p", "aspect_ratio": "16:9" },
  "options": { "external_task_id": "vouy-123" }
}
```

```json
{
  "code": 0,
  "message": "...",
  "request_id": "REQUEST_ID",
  "data": { "id": "TASK_ID", "status": "submitted", "create_time": 0, "update_time": 0, "external_id": "vouy-123" }
}
```

Finished task object, as listed for the query call:

```json
{
  "id": "TASK_ID",
  "status": "succeeded",
  "outputs": [{ "type": "video", "id": "VIDEO_ID", "url": "https://.../out.mp4", "duration": "5" }]
}
```

- Success value of `code` is assumed to be 0. [UNVERIFIED]
- Whether the query wraps tasks in `data` directly or in `data.result` was unclear. Parse both. [UNVERIFIED]
- Image to video passes images in a `contents` array: `{"type":"first_frame","url":"..."}`. Where the prompt goes in that request was not confirmed. [DOC-S] for the image, [UNVERIFIED] for the prompt.

Legacy endpoints (`POST /v1/videos/text2video` with `model_name`, motion control, lip sync, effects) use other names: `task_id`, `task_status`, `task_result.videos[].url`. Their success word is `succeed`, not `succeeded`. [DOC-S] https://kling.ai/document-api/api/video/motion-control/legacy

MCP: `https://kling.ai/mcp`, OAuth. [DOC-S] https://kling.ai/app/mcp/guide . Community posts also list `https://kling.ai/mcp/plugin` and `https://klingai.com/mcp/plugin` (China). [UNVERIFIED]

## Google: Gemini Omni Flash and Veo

Source: `google-genai` 3.12.0 on PyPI. Docs: https://ai.google.dev/gemini-api/docs/omni

### Veo status

- Veo 2.0, 3.0 and 3.1 preview are shut down on the Gemini API. [DOC-S] https://ai.google.dev/gemini-api/docs/deprecations
- Veo 3.1 lives on Google Cloud (Gemini Enterprise Agent Platform, formerly Vertex AI) as `veo-3.1-generate-001` and `veo-3.1-fast-generate-001`. Listed retirement is 2027-05-04 or later. [DOC-S] https://docs.cloud.google.com/gemini-enterprise-agent-platform/models/veo/3-1-generate
- That route needs a Google Cloud project and OAuth tokens. It uses `:predictLongRunning` to start and `:fetchPredictOperation` with `operationName` to poll. [DOC-S] Exact body fields were not confirmed. [UNVERIFIED]
- Easier ways to reach Veo 3.1 with a plain key: Runway (`veo3.1`), ElevenLabs flows (`veo-3.1-generate-001`). [SDK]

### Gemini Omni Flash (the Gemini API video route)

| Fact | Value | Flag |
|---|---|---|
| Base URL | `https://generativelanguage.googleapis.com` | [SDK] |
| Auth | `x-goog-api-key: {key}` | [SDK] |
| Create | `POST /v1beta/interactions` | [SDK] |
| Get | `GET /v1beta/interactions/{id}` | [SDK] |
| Cancel | `POST /v1beta/interactions/{id}/cancel` | [SDK] |
| Model | `gemini-omni-1.2-flash`. `gemini-omni-1.1-flash` now routes to it. | [SDK] for ids, [DOC-S] for routing |
| Aspect ratio | `16:9`, `9:16` | [SDK] |
| Resolution | `360p`, `720p` (default), `1080p`, `4k` | [SDK] |
| Duration | String such as `"10s"`. 3 to 15 seconds, default 10. | [SDK] for the type, [DOC-S] for the range |
| Delivery | `inline` (base64) or `uri` | [SDK] |
| Tasks | `text_to_video`, `image_to_video`, `reference_to_video`, `edit`, `extend`, `upscale` in `generation_config.video_config.task` | [SDK] |
| States | `queued`, `in_progress`, `completed`, `failed`, `cancelled`, `incomplete`, `requires_action`, `budget_exceeded`, `idle`, `requires_continuation` | [SDK] |
| `background: true` | The field exists on model interactions. Support by Omni was not confirmed. | [SDK] for the field, [UNVERIFIED] for Omni |

```http
POST /v1beta/interactions HTTP/1.1
Host: generativelanguage.googleapis.com
x-goog-api-key: GEMINI_API_KEY
Content-Type: application/json

{
  "model": "gemini-omni-1.2-flash",
  "input": [
    { "type": "image", "mime_type": "image/png", "data": "BASE64" },
    { "type": "text", "text": "The boat starts to move" }
  ],
  "response_format": {
    "type": "video",
    "aspect_ratio": "16:9",
    "resolution": "1080p",
    "duration": "5s",
    "delivery": "uri"
  },
  "generation_config": { "video_config": { "task": "image_to_video" } }
}
```

```json
{
  "id": "INTERACTION_ID",
  "status": "completed",
  "model": "gemini-omni-1.2-flash",
  "steps": [
    {
      "type": "model_output",
      "content": [{ "type": "video", "mime_type": "video/mp4", "uri": "https://.../files/FILE_ID" }]
    }
  ]
}
```

- `output_video` is an SDK helper. Over REST, read the video from the `model_output` step. [DOC-S]
- With `delivery: "uri"`, save the `uri` from the create reply. A later GET returns inline base64 instead. [DOC-S]
- Poll the file until its state is `ACTIVE`, then download `GET /v1beta/files/{name}:download?alt=media`. [DOC-S] for the state, [SDK] for the path.
- No official curl example for Omni was seen. The body above is built from the SDK types. Test it first.
- Developers report intermittent 400 errors on image to video (seen on 1.1). [DOC-S, forum post, not confirmed by Google] https://discuss.ai.google.dev/t/206216

Other Google ids in the SDK: images `gemini-3.1-flash-image`, `gemini-3-pro-image`, `gemini-3.1-flash-lite-image`. Speech `gemini-3.8-flash-tts`, `gemini-3.8-flash-lite-tts`. Music `lyria-4`, `lyria-3.5`. [SDK]

MCP: no official Google remote MCP server for media generation was found. [UNVERIFIED]

## OpenAI

Source: `openai` 3.76.1 on PyPI. Docs: https://developers.openai.com/api/docs/deprecations

### Video

Do not build an adapter. The Sora API was discontinued on 2026-09-24. [DOC-S] https://help.openai.com/en/articles/20001152-what-to-know-about-the-sora-discontinuation . The SDK still has `/videos` methods. They are marked deprecated with that date. [SDK]

### Images

| Fact | Value | Flag |
|---|---|---|
| Base URL | `https://api.openai.com/v1` | [SDK] |
| Auth | `Authorization: Bearer {key}` | [SDK] |
| Create | `POST /images/generations` | [SDK] |
| Edit | `POST /images/edits` | [SDK] |
| Models | `gpt-image-2.6-flare` (fast), `gpt-image-2.6-sunburst` (detail) | [SDK] |
| Being removed | `gpt-image-2` on 2027-02-10. `gpt-image-1.5`, `gpt-image-1-mini` had an announced date of 2026-12-01. `gpt-image-1`, `dall-e-2`, `dall-e-3` are gone. | [SDK] |
| Size | `auto`, `1024x1024`, `1536x1024`, `1024x1536`, or custom `WIDTHxHEIGHT` with edges in multiples of 16, up to 3840 | [SDK] |
| Output format | `png`, `webp`, `jpeg`, `gif`, `svg` (`gif` and `svg` need extra access) | [SDK] |
| Background | `transparent`, `opaque`, `auto`. Transparent needs png or webp. | [SDK] |
| Reply | Always base64 for GPT image models. Synchronous. | [SDK] |

```http
POST /v1/images/generations HTTP/1.1
Host: api.openai.com
Authorization: Bearer OPENAI_API_KEY
Content-Type: application/json

{
  "model": "gpt-image-2.6-flare",
  "prompt": "Title card background, soft paper texture",
  "size": "1536x864",
  "quality": "high",
  "output_format": "png",
  "n": 1
}
```

```json
{ "created": 0, "output_format": "png", "size": "1536x864", "data": [{ "b64_json": "BASE64" }] }
```

### Text to speech

| Fact | Value | Flag |
|---|---|---|
| Create | `POST /audio/speech`. Replies with audio bytes. | [SDK] |
| Shutdown | All Speech API models stop on 2027-01-06 | [SDK] |
| Suggested replacement | `gpt-realtime-2.1-mini` on the Realtime API. It is not accepted by `/audio/speech`. | [SDK], [DOC-S] |
| Input limit | 4096 characters | [SDK] |
| Voices | `alloy ash ballad coral echo fable onyx nova sage shimmer verse marin cedar`, or `{"id":"voice_..."}` | [SDK] |
| Formats | `mp3 opus aac flac wav pcm` | [SDK] |

```json
{ "model": "gpt-4o-mini-tts", "input": "Welcome back.", "voice": "marin", "response_format": "wav" }
```

Advice: do not ship this as a default voice provider. It has two weeks left. The Realtime replacement is conversational. Developers on OpenAI's forum say exact reading of a script is not guaranteed. [DOC-S, forum]

Custom voices need a consent recording first: `POST /audio/voice_consents` with `name`, `language`, `recording`. Then `POST /audio/voices` with `name`, `audio_sample`, `consent` (the consent id). [SDK] Only eligible customers can use it. [DOC-S] https://developers.openai.com/api/docs/guides/custom-voices

MCP: `https://developers.openai.com/mcp` is read-only documentation with no login. No official media MCP server was found. [DOC-S] https://developers.openai.com/learn/docs-mcp

## ElevenLabs

Source: `elevenlabs` 2.86.0 on PyPI. Docs: https://elevenlabs.io/docs

| Fact | Value | Flag |
|---|---|---|
| Base URL | `https://api.elevenlabs.io`. Also `api.us.`, `api.eu.residency.`, `api.in.residency.`, `api.sg.residency.` hosts. | [SDK] |
| Auth | `xi-api-key: {key}` | [SDK] |
| Speech | `POST /v1/text-to-speech/{voice_id}?output_format=...`. Replies with audio bytes. | [SDK] |
| Speech with timing | `POST /v1/text-to-speech/{voice_id}/with-timestamps`. Good for captions. | [SDK] |
| Voices | `GET /v2/voices` | [SDK] |
| Sound effects | `POST /v1/sound-generation` with `text`, `duration_seconds` (0.5 to 30), `loop`, `prompt_influence` (0 to 1), `model_id` | [SDK] |
| Music | `POST /v1/music` with `prompt`, `music_length_ms` (3000 to 600000), `force_instrumental`, `model_id` | [SDK] |
| Speech to text | `POST /v1/speech-to-text` | [SDK] |
| Voice changer | `POST /v1/voice-changer/{voice_id}` | [SDK] |
| Isolation | `POST /v1/audio-isolation` | [SDK] |
| Dubbing | `POST /v1/dubbing`, `GET /v1/dubbing/{id}` | [SDK] |
| Lip sync | `POST /v1/lipsync`, `GET /v1/lipsync/{id}`. States include `preparing`, `queued`, `processing`, `completed`, `rejected`, `failed`. | [SDK] |
| Instant clone | `POST /v1/voices/add`, multipart, `name` and `files`. Reply has `voice_id`, `requires_verification`. | [SDK] |
| Professional clone check | `/v1/voices/pvc/{voice_id}/captcha` and `/verification` | [SDK] |
| Models | Speech `eleven_v4`, `eleven_v4_turbo`, `eleven_v3`, `eleven_multilingual_v2`, `eleven_flash_v2_5`. Sound `eleven_text_to_sound_v3`, `eleven_text_to_sound_v2`. Music `music_v2_5`, `music_v2`, `music_v1`. Transcription `scribe_v3`, `scribe_v2`. | [SDK] |
| Live model list | `GET /v1/models`. Check `can_do_text_to_speech`. Prefer this to a fixed list. | [SDK] |

`output_format` values include `mp3_44100_128`, `pcm_48000`, `wav_48000`. 44.1 kHz PCM and WAV need the Pro tier or above. 192 kbps mp3 needs Creator or above. Use `mp3_44100_128` as the safe default. [SDK]

```http
POST /v1/text-to-speech/VOICE_ID?output_format=mp3_44100_128 HTTP/1.1
Host: api.elevenlabs.io
xi-api-key: ELEVENLABS_API_KEY
Content-Type: application/json

{
  "text": "Welcome back.",
  "model_id": "eleven_multilingual_v2",
  "voice_settings": { "stability": 0.5, "similarity_boost": 0.75 },
  "previous_text": "",
  "seed": 7
}
```

The reply is binary audio, not JSON. `previous_text` and `next_text` help join lines made in separate calls. [SDK]

Speech to text takes a form with `model_id`, `file`, `language_code`, `timestamps_granularity`, `diarize`, `tag_audio_events`. The reply has `language_code`, `text` and `words[]` with `text`, `start`, `end`, `type` (`word`, `spacing`, `audio_event`) and `speaker_id`. [SDK]

Video and image jobs are a public API too. [SDK] It needs the Pro plan or a larger one and a key with the Image & Video permission. A smaller plan gets 402. [DOC-S] https://elevenlabs.io/docs/eleven-api/guides/cookbooks/image-and-video

- `POST /v1/flows/video`, `GET /v1/flows/video/{id}`. Models: `veo-3.1-generate-001`, `veo-3.1-fast-generate-001`, `bytedance-seedance-v2`, `bytedance-seedance-v2-fast`, `bytedance-seedance-v2-mini`, `bytedance-seedance-v2.5`, `creatify-aurora`, `creatify-aurora-2`.
- Seedance takes 4 to 15 seconds, and v2.5 up to 30. [DOC-S] v2.5 has no `seed`, and with a first frame it takes only `auto` as its shape. The fast and mini models stop at 720p. The largest size is `4k` here and `4K` for Veo. [SDK]
- `start_frame` and `end_frame` hold pictures as `{"type": "inline_base64", "content_base64", "mime_type"}`. [SDK]
- `POST /v1/flows/image`, `GET /v1/flows/image/{id}` with `model_id`, `prompt`, `images[]`, `aspect_ratio`, `resolution`. [SDK]
- Picture models and the most pictures they draw from: `gemini-3.1-flash-image` and `gemini-3.1-flash-lite-image` 14, `gemini-3-pro-image` 10, `gemini-2.5-flash-image` 5, `gpt-image-2`, `gpt-image-2.6-flare`, `gpt-image-2.6-sunburst` and their 2.5 versions 10, `gpt-image-1` and `gpt-image-1.5` 5, `bytedance-seedream-5-lite` and `-pro` 10. [SDK]
- The ByteDance models are off until ElevenLabs support allows them for an account. [SDK]
- `content_url` ends after about an hour. Failed jobs are not charged. [SDK]
- States: `pending`, `generating`, `completed`, `failed`.

```json
{
  "model_id": "veo-3.1-generate-001",
  "prompt": "A slow pan across a harbour",
  "aspect_ratio": "16:9",
  "resolution": "1080p",
  "duration_secs": 8,
  "generate_audio": true
}
```

```json
{ "id": "GENERATION_ID", "status": "completed", "content_url": "https://.../out.mp4", "content_mime_type": "video/mp4" }
```

MCP: `https://api.elevenlabs.io/v1/mcp` has all tools. `https://api.elevenlabs.io/v1/mcp-creative` has only the creative tools and fits a video editor better. Both use OAuth. No API key. [DOC-S] https://elevenlabs.io/docs/eleven-creative/mcp.md , seen again 2026-12-25. The page advises against connecting both.

## Fish Audio

Source: `fish-audio-sdk` 1.23.0 on PyPI, read 2026-12-25. Docs: https://docs.fish.audio

| Fact | Value | Flag |
|---|---|---|
| Base URL | `https://api.fish.audio` | [SDK] |
| Auth | `Authorization: Bearer {key}` | [SDK] |
| Page for keys | `https://fish.audio/app/api-keys` | [UNVERIFIED] |
| Speech | `POST /v1/tts`. The model goes in the header `model`. Replies with audio bytes. | [SDK] |
| Models | `s3-pro`, `s3-pro-free`, `s2.1-pro`, `s2-pro`, `drama-3`. `s1` ends 2026-12-31. | [SDK] |
| Body | `text`, `reference_id`, `format`, `mp3_bitrate`, `latency`, `language`, `normalize`, `prosody` with `speed` 0.5 to 2 and `volume`, `temperature`, `top_p` | [SDK] |
| JSON as the body | The SDK sends MessagePack. The page says that JSON works too. | [DOC-S] https://docs.fish.audio/api-reference/endpoint/openapi-v1/text-to-speech |
| Voice | `reference_id` is the id of a voice. Without it the service takes a voice of its own. Which one is not said. | [SDK] for the field, [UNVERIFIED] for the voice |
| Copy in the call | `references[]` with `audio` and `text` copies a voice from a sample. The adapter does not offer it, and as an extra setting it counts as a copied voice. | [SDK] |
| Own voices | `GET /model?self=true&page_size=&page_number=` with `items[]` (`_id`, `title`, `type`) and `has_more` | [SDK] |
| Credit | `GET /wallet/self/api-credit` with `credit` as text | [SDK] |
| Speech to text | `POST /v1/asr`, header `model: transcribe-2-pro`, a form with `audio`, `language`, `ignore_timestamps`, `diarize`, `tag_audio_events`. `transcribe-1` ends 2026-12-31. | [SDK] for the fields, [DOC-S] for the form: https://docs.fish.audio/api-reference/endpoint/openapi-v1/speech-to-text |
| Its reply | `text`, `duration`, `segments[]` with `text`, `start`, `end`, `language_code`, `speaker_turns[]` | [SDK] |
| Longest recording | 60 minutes | [DOC-S] https://docs.fish.audio/features/speech-to-text |
| What speech is charged by | Bytes of the text in UTF-8 | [DOC-S] https://docs.fish.audio pricing page |
| Pictures and video | No API found. The web app and the MCP server make them. | [DOC-S] https://docs.fish.audio/overview/mcp |

Every voice in the library is made by somebody, and the API does not say from whom. So the adapter treats the voices of the account as copied and any other id as unknown. Both need a recorded yes. Only speech without a named voice goes without one.

Where a segment holds several words, the adapter shares its time among them by their length. Such times are close, not measured.

MCP: `https://api.fish.audio/mcp`, Streamable HTTP, OAuth in the browser with the choice of a team. Tools for voices, speech, transcription, pictures and video. Video needs the Plus plan or a larger one. [DOC-S] https://docs.fish.audio/overview/mcp . `https://docs.fish.audio/mcp` only searches the docs.

## fal

Source: `fal-client` 1.1.1 on PyPI. Docs: https://fal.ai/docs/api-reference/inference-api/queue/submit

| Fact | Value | Flag |
|---|---|---|
| Queue host | `https://queue.fal.run` | [SDK] |
| Synchronous host | `https://fal.run` | [SDK] |
| Auth | `Authorization: Key {FAL_KEY}` | [SDK] |
| Create | `POST https://queue.fal.run/{endpoint-id}`. The body is the model input itself. | [SDK] |
| Create reply | `request_id`, `status_url`, `response_url`, `cancel_url` | [SDK] |
| Poll | `GET {status_url}?logs=true` | [SDK] |
| States | `IN_QUEUE` (with `queue_position`), `IN_PROGRESS`, `COMPLETED` | [SDK] |
| Result | `GET {response_url}` returns the model output | [SDK] |
| Webhook | Query parameter `fal_webhook` | [SDK] |
| Upload | `POST https://rest.fal.ai/storage/upload/initiate?storage_type=gcs` with `file_name`, `content_type`. Then PUT to `upload_url`. Use `file_url`. | [SDK] |
| Retention | Sources differ. FAQ says at least 7 days. Another page says the account setting decides. Files are public to anyone with the link by default. | [DOC-S] |

`COMPLETED` also covers failed and cancelled requests. Check `error` and `error_type` in the status reply, and the HTTP code of the result. This is the main trap in this adapter. [SDK] for the fields, [DOC-S] for the behaviour.

Use the URLs from the reply. Do not build them. For endpoint ids with more than two parts, the SDK builds them from the owner and app name only. [SDK]

Video endpoint seen on fal's page: `bytedance/seedance-2.5/us/text-to-video`. Many others exist. [DOC-S] https://fal.ai/seedance-2.5

```http
POST /bytedance/seedance-2.5/us/text-to-video HTTP/1.1
Host: queue.fal.run
Authorization: Key FAL_KEY
Content-Type: application/json

{ "prompt": "A slow pan across a harbour", "duration": "10", "resolution": "1080p", "aspect_ratio": "16:9" }
```

```json
{
  "request_id": "REQUEST_ID",
  "status_url": "https://queue.fal.run/.../requests/REQUEST_ID/status",
  "response_url": "https://queue.fal.run/.../requests/REQUEST_ID",
  "cancel_url": "https://queue.fal.run/.../requests/REQUEST_ID/cancel"
}
```

```json
{ "status": "COMPLETED", "logs": null, "metrics": {}, "error": null }
```

```json
{ "video": { "url": "https://.../out.mp4" } }
```

MCP:

- `https://mcp.fal.ai/mcp-relay`. OAuth with no header. Clients without OAuth send `Authorization: Key {key_id}:{key_secret}`. [DOC-S] https://fal.ai/mcp
- `https://mcp.fal.ai/mcp` with a Bearer key is the old setup and returns 401. Some fal pages still show it. [DOC-S]
- `https://api.fal.ai/v1/mcp/platform` is a separate platform server. It uses `Authorization: Key`. [DOC-S] https://fal.ai/docs/documentation/setting-up/platform-mcp

## Replicate

Source: `replicate` 1.0.7 on PyPI (May 2025) and https://replicate.com/docs/reference/http

| Fact | Value | Flag |
|---|---|---|
| Base URL | `https://api.replicate.com` | [SDK] |
| Auth | `Authorization: Bearer {REPLICATE_API_TOKEN}` | [SDK] |
| Create, official models | `POST /v1/models/{owner}/{name}/predictions` with `{"input":{...}}` | [SDK] |
| Create, by version | `POST /v1/predictions` with `{"version","input"}` | [SDK] |
| Poll | `GET /v1/predictions/{id}` | [SDK] |
| Cancel | `POST /v1/predictions/{id}/cancel` | [SDK] |
| States | `starting`, `processing`, `succeeded`, `failed`, `canceled` | [SDK] |
| Wait header | `Prefer: wait=n`, n from 1 to 60 seconds | [SDK] for the header, [DOC-S] for the range |
| Upload | `POST /v1/files`, multipart | [SDK] |
| Retention | Input, output and logs are deleted after 1 hour by default. `output` then reads as null. | [DOC-S] |

`output` has no fixed shape. It can be a URL string, an array of URLs or an object. It depends on the model. Read the model's schema or handle all three. [SDK]

```http
POST /v1/models/OWNER/MODEL/predictions HTTP/1.1
Host: api.replicate.com
Authorization: Bearer REPLICATE_API_TOKEN
Content-Type: application/json

{ "input": { "prompt": "A slow pan across a harbour" } }
```

```json
{
  "id": "PREDICTION_ID",
  "status": "succeeded",
  "output": "https://.../out.mp4",
  "error": null,
  "urls": { "get": "https://api.replicate.com/v1/predictions/PREDICTION_ID", "cancel": "https://api.replicate.com/v1/predictions/PREDICTION_ID/cancel" }
}
```

No specific Replicate video model id was checked. [UNVERIFIED]

MCP: `https://mcp.replicate.com/sse`. The user logs in on the web and gives a Replicate API token. This is an SSE address, so the VOUY client needs SSE support for it. [DOC-S] https://mcp.replicate.com/

## Stability AI

No current SDK was found. The `stability-sdk` package dates from May 2024. Docs: https://docs.stability.ai/api-reference

| Fact | Value | Flag |
|---|---|---|
| Base URL | `https://api.stability.ai`. The extracts showed paths only, not the host. | [UNVERIFIED] |
| Auth | API key in the `authorization` header. Bearer prefix assumed. | [DOC-S] for the header, [UNVERIFIED] for the prefix |
| Images | `POST /v2beta/stable-image/generate/ultra`, `/core`, `/sd3` | [DOC-S] |
| Body | Must be `multipart/form-data` | [DOC-S] |
| Fields | `prompt` (required), `image`, `strength`, `aspect_ratio`, `negative_prompt`, `seed`, `output_format` (`png` default, `jpeg`, `webp`) | [DOC-S] |
| Reply | `Accept: image/*` gives bytes, with `finish-reason` and `seed` as headers. `Accept: application/json` gives base64. | [DOC-S] |
| Audio | `POST /v2beta/audio/stable-audio/text-to-audio` (Stable Audio 3.0). Older path `/v2beta/audio/stable-audio-2/text-to-audio` is still listed. | [DOC-S] |
| Audio poll | `GET /v2beta/audio/results/{id}`. 202 means running. 200 returns the result. Results last 24 hours. Use the same key. | [DOC-S] |
| Audio body fields | Not confirmed beyond a prompt of up to 10,000 characters | [UNVERIFIED] |
| Video | Discontinued 2025-07-24 | [DOC-S] |

```http
POST /v2beta/stable-image/generate/ultra HTTP/1.1
Host: api.stability.ai
Authorization: Bearer STABILITY_API_KEY
Accept: image/*
Content-Type: multipart/form-data; boundary=X

--X
Content-Disposition: form-data; name="prompt"

Soft paper texture, title card background
--X
Content-Disposition: form-data; name="aspect_ratio"

16:9
--X
Content-Disposition: form-data; name="output_format"

png
--X--
```

MCP: no official server was found. The ones listed online are community projects that say they are not affiliated. [UNVERIFIED]

## How MCP clients are configured

`vouy-mcp` and port 7777 are placeholders. Use the real binary name and port.

| Client | File | Top key | Remote URL key | Flag |
|---|---|---|---|---|
| Claude Desktop | macOS `~/Library/Application Support/Claude/claude_desktop_config.json`. Windows `%APPDATA%\Claude\claude_desktop_config.json`. Linux under `~/.config`. | `mcpServers` | none, use the Connectors screen | [DOC-S] |
| Claude Code | `.mcp.json` in the project, or `~/.claude.json` | `mcpServers` | `url` with `"type":"http"` | Verified by running CLI 2.1.357 |
| Cursor | `.cursor/mcp.json` or `~/.cursor/mcp.json` | `mcpServers` | `url` | [DOC-S] |
| VS Code | `.vscode/mcp.json` or user profile | `servers` | `url` with `"type":"http"` | [DOC-S] |
| Windsurf | `~/.codeium/windsurf/mcp_config.json`. Devin docs also name `~/.config/devin/mcp_config.json`. | `mcpServers` | `serverUrl` | [DOC-S], path conflict |
| Zed | `settings.json` | `context_servers` | `url` | [DOC-S] |
| Gemini CLI | `settings.json` | `mcpServers` | `httpUrl` for HTTP, `url` for SSE | [DOC-S] |
| Codex | `config.toml` | `[mcp_servers.NAME]` | `url` | [DOC-S] |

### Claude Desktop, stdio only

```json
{
  "mcpServers": {
    "vouy": {
      "command": "/Applications/VOUY Video.app/Contents/MacOS/vouy-mcp",
      "args": ["--stdio"],
      "env": { "VOUY_LOG": "info" }
    }
  }
}
```

Restart the app after a change. Remote servers are added under Connectors. Claude reaches them from Anthropic's cloud, not from the user's computer. So a server on `127.0.0.1` cannot be added as a connector. VOUY must offer stdio for Claude Desktop. [DOC-S] https://support.claude.com/en/articles/11175166-get-started-with-custom-connectors-using-remote-mcp

### Claude Code

This is the exact output of `claude mcp add --scope project` in version 2.1.357, run in a scratch folder.

```json
{
  "mcpServers": {
    "vouy": {
      "type": "stdio",
      "command": "/usr/local/bin/vouy-mcp",
      "args": ["--stdio"],
      "env": { "VOUY_LOG": "info" }
    },
    "vouy-http": {
      "type": "http",
      "url": "http://127.0.0.1:7777/mcp",
      "headers": { "Authorization": "Bearer TOKEN" }
    }
  }
}
```

```sh
claude mcp add vouy -e VOUY_LOG=info -- /usr/local/bin/vouy-mcp --stdio
claude mcp add --transport http vouy-http http://127.0.0.1:7777/mcp --header "Authorization: Bearer TOKEN"
```

Transports are `stdio`, `sse`, `http`. `add-json` also takes `ws`. Scopes are `local` (default), `user`, `project`. Values support `${VAR}` and `${VAR:-default}`. [DOC-S] for expansion: https://code.claude.com/docs/en/mcp

### Cursor

```json
{
  "mcpServers": {
    "vouy": { "command": "/usr/local/bin/vouy-mcp", "args": ["--stdio"], "env": { "VOUY_LOG": "info" } },
    "vouy-http": { "url": "http://127.0.0.1:7777/mcp", "headers": { "Authorization": "Bearer ${env:VOUY_TOKEN}" } }
  }
}
```

The project file wins over the global file. `envFile` works for stdio only. A fixed OAuth client goes in `auth` with `CLIENT_ID`, optional `CLIENT_SECRET` and `scopes`. [DOC-S] https://cursor.com/docs/mcp

### VS Code

```json
{
  "inputs": [{ "type": "promptString", "id": "vouy-token", "description": "VOUY token", "password": true }],
  "servers": {
    "vouy": { "type": "stdio", "command": "/usr/local/bin/vouy-mcp", "args": ["--stdio"] },
    "vouy-http": {
      "type": "http",
      "url": "http://127.0.0.1:7777/mcp",
      "headers": { "Authorization": "Bearer ${input:vouy-token}" }
    }
  }
}
```

[DOC-S] https://code.visualstudio.com/docs/agents/reference/mcp-configuration.md

### Windsurf, Zed, Gemini CLI

```json
{ "mcpServers": { "vouy-http": { "serverUrl": "http://127.0.0.1:7777/mcp", "headers": { "Authorization": "Bearer ${env:VOUY_TOKEN}" } } } }
```

```json
{ "context_servers": { "vouy": { "command": "/usr/local/bin/vouy-mcp", "args": ["--stdio"], "env": {} } } }
```

```json
{ "mcpServers": { "vouy-http": { "httpUrl": "http://127.0.0.1:7777/mcp", "headers": { "Authorization": "Bearer TOKEN" } } } }
```

In order: Windsurf https://docs.windsurf.com/plugins/cascade/mcp , Zed https://zed.dev/docs/ai/mcp , Gemini CLI https://geminicli.com/docs/reference/configuration/ . All [DOC-S].

### Codex

```toml
[mcp_servers.vouy]
command = "/usr/local/bin/vouy-mcp"
args = ["--stdio"]

[mcp_servers.vouy.env]
VOUY_LOG = "info"

[mcp_servers.vouy_http]
url = "http://127.0.0.1:7777/mcp"
bearer_token_env_var = "VOUY_TOKEN"
```

[DOC-S] https://developers.openai.com/codex/config-reference

## What the VOUY MCP client must support

- Remote HTTP with OAuth in the system browser. Runway, Higgsfield, Kling and ElevenLabs offer OAuth and no key for MCP. Without OAuth the VOUY client cannot reach them. [DOC-S]
- Custom headers, for fal (`Authorization: Key ...`) and Luma (API key).
- SSE, for Replicate.
- stdio, for local servers.
- Import of a pasted config in any of the shapes above. Accept `mcpServers`, `servers` and `context_servers`. Accept `url`, `httpUrl` and `serverUrl`.
- Approval in the UI before a tool call that spends credits. MCP generation spends the user's plan credits. [DOC-S]
- Before running a stdio server from an imported project file, ask the user. Such a file can run any command. Zed restricts this by default for the same reason. [DOC-S] https://zed.dev/blog/secure-by-default

Seed entries for a "connect a provider" list:

```json
{
  "mcpServers": {
    "runway": { "type": "http", "url": "https://mcp.runwayml.com/mcp" },
    "higgsfield": { "type": "http", "url": "https://mcp.higgsfield.ai/mcp" },
    "luma": { "type": "http", "url": "https://agents.lumalabs.ai/mcp" },
    "kling": { "type": "http", "url": "https://kling.ai/mcp" },
    "elevenlabs": { "type": "http", "url": "https://api.elevenlabs.io/v1/mcp-creative" },
    "fish-audio": { "type": "http", "url": "https://api.fish.audio/mcp" },
    "fal": { "type": "http", "url": "https://mcp.fal.ai/mcp-relay" },
    "hugging-face": { "type": "http", "url": "https://huggingface.co/mcp?login" },
    "replicate": { "type": "sse", "url": "https://mcp.replicate.com/sse" }
  }
}
```

The addresses of Higgsfield, ElevenLabs, Fish Audio, fal, Replicate and Hugging Face were seen on the makers' own pages on 2026-12-25. [DOC-S] https://higgsfield.ai/creator-hub/help-center/integrations/how-do-i-connect-higgsfield-to-ai-agent , https://fal.ai/docs/documentation/setting-up/mcp , https://huggingface.co/docs/hub/agents-mcp . Hugging Face runs the tools of Spaces that the person chooses, so what they make is not known here.

Left out: HeyGen has an official server at `https://mcp.heygen.com/mcp/v1/`, but it lets in only programs that HeyGen has put on its list. [DOC-S] https://developers.heygen.com/docs/mcp/overview

Rust: the official crate `rmcp` is at 3.17.0, published 2026-12-22 (crates.io). Its OAuth and SSE support was not checked here. [UNVERIFIED]

An MCP login and an API key are separate accounts of credit for Runway and Higgsfield. The UI should say which one a job will use. [DOC-S]

## Voice generation: consent and disclosure

This is engineering guidance, not legal advice. A lawyer should review the final wording and flow.

### Provider rules

| Provider | Rule | Flag and source |
|---|---|---|
| ElevenLabs, instant clone | The user must confirm they have the rights to the voice before each upload. Another person's voice needs their consent. | [DOC-S] https://elevenlabs.io/blog/voice-cloning-deep-dive |
| ElevenLabs, professional clone | Only your own voice. Not another person's, even with their consent. They can make their own and share it. | [DOC-S] https://help.elevenlabs.io/hc/en-us/articles/36842751624209 |
| ElevenLabs, API | The instant clone call has no consent field. The caller must collect consent. The reply can say `requires_verification`. | [SDK] |
| Fish Audio | `references[]` in a speech call copies a voice with no field for consent | [SDK] |
| OpenAI | A consent recording with a fixed phrase is required, and must match the sample speaker. Adult voices only. Tell listeners the speech is AI-generated. Keep watermarks and provenance data. | [SDK] for the API step, [DOC-S] https://developers.openai.com/api/docs/guides/custom-voices |
| Runway | Explicit consent is required. The web app records the speaker giving it. No clones from public recordings or downloaded clips. | [DOC-S] https://help.runwayml.com/hc/en-us/articles/29828787723411-Voice-verification |
| Runway, API | `POST /v1/voices` with an audio sample has no consent field. The `seed_audio` speech model also takes a `reference-audio` voice sample in the call itself. Treat both as cloning. Whether the API adds another check was not confirmed. | [SDK] for the shape, [UNVERIFIED] for the check |

### Law

| Law | Point that matters here | Flag and source |
|---|---|---|
| EU AI Act, Article 50 | Applies since 2026-08-02. Whoever publishes a deepfake, audio included, must disclose it clearly at first exposure. The provider's hidden mark is not enough on its own. | [DOC-S] https://digital-strategy.ec.europa.eu/en/faqs/transparency-obligations-under-article-50-ai-act |
| EU AI Act, Article 50(2) | Providers must mark output in a machine-readable way. Systems on the market before 2026-08-02 had until 2026-12-02. That date has passed. | [DOC-S] same page |
| Tennessee ELVIS Act | Protects voice, including a simulation of it. Also creates liability for a tool whose primary purpose is making a specific person's voice or likeness without permission. The exact final text should be checked. | [DOC-S] https://law.justia.com/codes/tennessee/title-47/chapter-25/part-11/section-47-25-1105/ |
| Illinois BIPA | A voiceprint is a biometric identifier. Written notice and a written release are needed before collecting one. A public retention policy is needed. | [DOC-S] https://www.ilga.gov/documents/legislation/ilcs/documents/074000140K15.htm |
| California AB 2602 | A contract term for a digital replica can be void without a reasonably specific description of the uses and proper representation. | [UNVERIFIED], secondary legal sources only |
| California AB 1836 | Replicas of dead performers need the estate's consent. Sources disagree on the effective date. | [UNVERIFIED] |
| US NO FAKES Act | Not law as of late October 2026. | [UNVERIFIED], secondary sources. Bill page: https://www.govtrack.us/congress/bills/119/s4591 |
| New York and other states or countries | Not researched | [UNVERIFIED] |

### What to build

1. Keep cloning apart from normal speech. Stock voices need no consent step. Cloned voices always do.
2. Before any clone upload, show a consent form. Fields: speaker name, "this is my voice" or "I have written consent", allowed uses, end date, date signed. Attach the signed file or recording. No box is ticked in advance.
3. Store the consent record next to the voice. Block generation when it is missing, expired or withdrawn. Offer a delete action that also calls the provider's delete endpoint.
4. An agent over MCP must not be able to clone a voice or confirm consent alone. A person must approve in the app window.
5. Do not compute or store a speaker embedding or voiceprint unless a feature needs it. If one does, treat it as biometric data. This includes local speaker identification. Whether diarisation counts under BIPA is a question for a lawyer. [UNVERIFIED]
6. Tag every generated clip in the project with provider, model, voice id, prompt and date.
7. On export, offer a visible or audible AI disclosure and write provenance metadata. FFmpeg re-encoding is expected to drop embedded Content Credentials, so the exporter must add them again. [UNVERIFIED], test this.
8. Never remove a provider's watermark or provenance data on purpose.
9. Block cloning of minors' voices. OpenAI forbids children's voices outright. [DOC-S]

## Open items to check with network access or a key

1. Open the pages marked [DOC-S]. Hosts that failed to resolve from this session: `docs.dev.runwayml.com`, `docs.higgsfield.ai`. Others were not tried.
2. Kling: Beijing host, `data` or `data.result`, where the prompt goes for image to video, old key support.
3. Gemini Omni: run one real request. Check `background`.
4. Stability: host, Bearer prefix, audio fields.
5. Higgsfield: result lifetime, and the shapes that Seedance and Seedream take over the API.
6. Replicate: pick video models and read their schemas.
7. fal: real retention for a default account.
8. Runway: the attribution wording and whether it applies to a desktop app where users bring their own key.
9. Fish Audio: the page for keys, JSON as the body, which voice speaks without `reference_id`, whether the form for speech to text takes `true` and `false` as text.
10. ElevenLabs: one picture and one video on a Pro plan, and how the shape of Seedance 2.5 with a first frame comes out.
