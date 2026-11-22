export type QuickstartLanguage = 'curl' | 'python' | 'node'

export const QUICKSTART_LANGUAGES: readonly QuickstartLanguage[] = ['curl', 'python', 'node']

export const CONFIG_SNIPPET = '[api]\ninference_api_enabled = true'

/** Same rule the server enforces for API Model Alias. */
const ALIAS_PATTERN = /^[a-z0-9][a-z0-9._-]{0,63}$/

export function isValidAlias(value: string): boolean {
  return ALIAS_PATTERN.test(value)
}

export function quickstartSnippet(language: QuickstartLanguage, baseUrl: string, model: string): string {
  switch (language) {
    case 'curl':
      return [
        `curl ${baseUrl}/chat/completions \\`,
        '  -H "Authorization: Bearer $INFERENCE_API_KEY" \\',
        '  -H "Content-Type: application/json" \\',
        `  -d '{"model": "${model}", "messages": [{"role": "user", "content": "Hello"}]}'`,
      ].join('\n')
    case 'python':
      return [
        'import os',
        'from openai import OpenAI',
        '',
        'client = OpenAI(',
        `    base_url="${baseUrl}",`,
        '    api_key=os.environ["INFERENCE_API_KEY"],',
        ')',
        '',
        'resp = client.chat.completions.create(',
        `    model="${model}",`,
        '    messages=[{"role": "user", "content": "Hello"}],',
        ')',
        'print(resp.choices[0].message.content)',
      ].join('\n')
    case 'node':
      return [
        'import OpenAI from "openai";',
        '',
        'const client = new OpenAI({',
        `  baseURL: "${baseUrl}",`,
        '  apiKey: process.env.INFERENCE_API_KEY,',
        '});',
        '',
        'const resp = await client.chat.completions.create({',
        `  model: "${model}",`,
        '  messages: [{ role: "user", content: "Hello" }],',
        '});',
        'console.log(resp.choices[0].message.content);',
      ].join('\n')
  }
}
