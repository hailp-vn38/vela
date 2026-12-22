import type { MessageKey } from '@/i18n/messages'

import { quickstartSnippet, type QuickstartLanguage } from './inferenceApiUi'

export type EndpointId = 'models' | 'model' | 'chat' | 'responses' | 'speech'

export interface EndpointParam {
  name: string
  type: string
  required?: boolean
  desc: MessageKey
}

export interface Endpoint {
  id: EndpointId
  method: 'GET' | 'POST'
  path: string
  title: MessageKey
  desc: MessageKey
  params: readonly EndpointParam[]
  notes: readonly MessageKey[]
  /** What the server answers; shown as is. */
  response: string
}

const MODEL_RESPONSE = '{"id": "cx/gpt-6-luna", "object": "model", "created": 1793000000, "owned_by": "openai_codex"}'

/** The routes of `/v1`, in step with `app/inference_api/router.rs` and `docs/api/inference-api.md`. */
export const ENDPOINTS: readonly Endpoint[] = [
  {
    id: 'chat',
    method: 'POST',
    path: '/chat/completions',
    title: 'inferenceApi.docs.chat.title',
    desc: 'inferenceApi.docs.chat.desc',
    params: [
      { name: 'model', type: 'string', required: true, desc: 'inferenceApi.docs.param.model' },
      { name: 'messages', type: 'array', required: true, desc: 'inferenceApi.docs.param.messages' },
      { name: 'stream', type: 'boolean', desc: 'inferenceApi.docs.param.stream' },
      { name: 'tools', type: 'array', desc: 'inferenceApi.docs.param.tools' },
      { name: 'max_completion_tokens', type: 'integer', desc: 'inferenceApi.docs.param.maxTokens' },
      { name: 'temperature', type: 'number', desc: 'inferenceApi.docs.param.temperature' },
      { name: 'reasoning_effort', type: 'string', desc: 'inferenceApi.docs.param.reasoning' },
    ],
    notes: ['inferenceApi.docs.chat.noteStream', 'inferenceApi.docs.note.textOnly'],
    response: `{
  "id": "chatcmpl-…",
  "object": "chat.completion",
  "choices": [
    {
      "index": 0,
      "message": {"role": "assistant", "content": "Hello!"},
      "finish_reason": "stop"
    }
  ],
  "usage": {"prompt_tokens": 8, "completion_tokens": 2, "total_tokens": 10}
}`,
  },
  {
    id: 'responses',
    method: 'POST',
    path: '/responses',
    title: 'inferenceApi.docs.responses.title',
    desc: 'inferenceApi.docs.responses.desc',
    params: [
      { name: 'model', type: 'string', required: true, desc: 'inferenceApi.docs.param.model' },
      { name: 'input', type: 'string | array', required: true, desc: 'inferenceApi.docs.param.input' },
      { name: 'instructions', type: 'string', desc: 'inferenceApi.docs.param.instructions' },
      { name: 'stream', type: 'boolean', desc: 'inferenceApi.docs.param.stream' },
      { name: 'tools', type: 'array', desc: 'inferenceApi.docs.param.tools' },
      { name: 'max_output_tokens', type: 'integer', desc: 'inferenceApi.docs.param.maxTokens' },
      { name: 'temperature', type: 'number', desc: 'inferenceApi.docs.param.temperature' },
      { name: 'reasoning.effort', type: 'string', desc: 'inferenceApi.docs.param.reasoning' },
    ],
    notes: [
      'inferenceApi.docs.responses.noteStateless',
      'inferenceApi.docs.responses.noteStream',
      'inferenceApi.docs.note.textOnly',
    ],
    response: `{
  "id": "resp_…",
  "object": "response",
  "status": "completed",
  "output": [
    {
      "type": "message",
      "role": "assistant",
      "content": [{"type": "output_text", "text": "Hello!"}]
    }
  ],
  "usage": {"input_tokens": 8, "output_tokens": 2, "total_tokens": 10}
}`,
  },
  {
    id: 'speech',
    method: 'POST',
    path: '/audio/speech',
    title: 'inferenceApi.docs.speech.title',
    desc: 'inferenceApi.docs.speech.desc',
    params: [
      { name: 'model', type: 'string', required: true, desc: 'inferenceApi.docs.param.speechModel' },
      { name: 'input', type: 'string', required: true, desc: 'inferenceApi.docs.param.speechInput' },
      { name: 'response_format', type: 'string', required: true, desc: 'inferenceApi.docs.param.speechFormat' },
      { name: 'voice', type: 'string', desc: 'inferenceApi.docs.param.voice' },
    ],
    notes: [
      'inferenceApi.docs.speech.noteAudio',
      'inferenceApi.docs.speech.noteCut',
      'inferenceApi.docs.speech.noteVoice',
    ],
    response: `HTTP/1.1 200 OK
Content-Type: audio/wav

<binary audio>`,
  },
  {
    id: 'models',
    method: 'GET',
    path: '/models',
    title: 'inferenceApi.docs.models.title',
    desc: 'inferenceApi.docs.models.desc',
    params: [],
    notes: [],
    response: `{
  "object": "list",
  "data": [
    ${MODEL_RESPONSE}
  ]
}`,
  },
  {
    id: 'model',
    method: 'GET',
    path: '/models/{id}',
    title: 'inferenceApi.docs.model.title',
    desc: 'inferenceApi.docs.model.desc',
    params: [{ name: 'id', type: 'path', required: true, desc: 'inferenceApi.docs.param.modelId' }],
    notes: [],
    response: MODEL_RESPONSE,
  },
]

export const API_ERRORS: readonly { status: number; code: string; desc: MessageKey }[] = [
  { status: 400, code: 'invalid_request', desc: 'inferenceApi.docs.error.invalidRequest' },
  { status: 400, code: 'unsupported_*', desc: 'inferenceApi.docs.error.unsupported' },
  { status: 401, code: 'invalid_api_key', desc: 'inferenceApi.docs.error.invalidKey' },
  { status: 404, code: 'model_not_found', desc: 'inferenceApi.docs.error.modelNotFound' },
  { status: 413, code: 'request_too_large', desc: 'inferenceApi.docs.error.tooLarge' },
  { status: 429, code: 'rate_limited', desc: 'inferenceApi.docs.error.rateLimited' },
  { status: 500, code: 'internal_error', desc: 'inferenceApi.docs.error.internal' },
  { status: 502, code: 'upstream_error', desc: 'inferenceApi.docs.error.upstream' },
  { status: 503, code: 'model_unavailable', desc: 'inferenceApi.docs.error.unavailable' },
]

export const ERROR_RESPONSE = `{
  "error": {
    "message": "The requested model does not exist.",
    "type": "invalid_request_error",
    "code": "model_not_found",
    "param": null
  }
}`

function python(baseUrl: string, lines: string[]): string {
  return [
    'import os',
    'from openai import OpenAI',
    '',
    'client = OpenAI(',
    `    base_url="${baseUrl}",`,
    '    api_key=os.environ["INFERENCE_API_KEY"],',
    ')',
    '',
    ...lines,
  ].join('\n')
}

function node(baseUrl: string, lines: string[], imports: string[] = []): string {
  return [
    ...imports,
    'import OpenAI from "openai";',
    '',
    'const client = new OpenAI({',
    `  baseURL: "${baseUrl}",`,
    '  apiKey: process.env.INFERENCE_API_KEY,',
    '});',
    '',
    ...lines,
  ].join('\n')
}

function curlGet(url: string): string {
  return [`curl ${url} \\`, '  -H "Authorization: Bearer $INFERENCE_API_KEY"'].join('\n')
}

function curlPost(url: string, body: string, output?: string): string {
  return [
    `curl ${url} \\`,
    '  -H "Authorization: Bearer $INFERENCE_API_KEY" \\',
    '  -H "Content-Type: application/json" \\',
    `  -d '${body}'${output ? ' \\' : ''}`,
    ...(output ? [`  -o ${output}`] : []),
  ].join('\n')
}

/** A request that runs as shown once `INFERENCE_API_KEY` is set. `model` is a chat model. */
export function endpointSnippet(
  id: EndpointId,
  language: QuickstartLanguage,
  baseUrl: string,
  model: string,
): string {
  switch (id) {
    case 'chat':
      return quickstartSnippet(language, baseUrl, model)
    case 'responses':
      return {
        curl: () => curlPost(`${baseUrl}/responses`, `{"model": "${model}", "input": "Hello"}`),
        python: () =>
          python(baseUrl, [`resp = client.responses.create(model="${model}", input="Hello")`, 'print(resp.output_text)']),
        node: () =>
          node(baseUrl, [
            `const resp = await client.responses.create({ model: "${model}", input: "Hello" });`,
            'console.log(resp.output_text);',
          ]),
      }[language]()
    case 'speech':
      return {
        curl: () =>
          curlPost(
            `${baseUrl}/audio/speech`,
            '{"model": "tts", "input": "Xin chào.", "response_format": "wav"}',
            'speech.wav',
          ),
        python: () =>
          python(baseUrl, [
            'with client.audio.speech.with_streaming_response.create(',
            '    model="tts",',
            '    voice="default",',
            '    input="Xin chào.",',
            '    response_format="wav",',
            ') as resp:',
            '    resp.stream_to_file("speech.wav")',
          ]),
        node: () =>
          node(
            baseUrl,
            [
              'const resp = await client.audio.speech.create({',
              '  model: "tts",',
              '  voice: "default",',
              '  input: "Xin chào.",',
              '  response_format: "wav",',
              '});',
              'await writeFile("speech.wav", Buffer.from(await resp.arrayBuffer()));',
            ],
            ['import { writeFile } from "node:fs/promises";'],
          ),
      }[language]()
    case 'models':
      return {
        curl: () => curlGet(`${baseUrl}/models`),
        python: () => python(baseUrl, ['for model in client.models.list():', '    print(model.id)']),
        node: () =>
          node(baseUrl, ['for await (const model of client.models.list()) {', '  console.log(model.id);', '}']),
      }[language]()
    case 'model':
      return {
        curl: () => curlGet(`${baseUrl}/models/${model}`),
        python: () => python(baseUrl, [`print(client.models.retrieve("${model}"))`]),
        node: () => node(baseUrl, [`console.log(await client.models.retrieve("${model}"));`]),
      }[language]()
  }
}
