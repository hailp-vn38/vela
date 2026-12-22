/** Each stage is drawn in a 300×160 box. Every shape enters and leaves at y = 80, so neighbours join into one line. */
const MID = 80
const WIDTH = 300

type Point = readonly [x: number, y: number]

function polyline(from: number, to: number, step: number, y: (x: number) => number): string {
  const points: Point[] = []
  for (let x = from; x < to; x += step) points.push([x, y(x)])
  points.push([to, y(to)])
  return points.map(([x, value], i) => `${i ? 'L' : 'M'}${x.toFixed(1)} ${value.toFixed(1)}`).join('')
}

/** 0 at both ends of the range, 1 in the middle. */
const swell = (x: number, from: number, to: number) => Math.sin((Math.PI * (x - from)) / (to - from))

const VOICE_START = 108
export const noise = polyline(0, VOICE_START, 3, x => MID + (Math.sin(x * 1.9) * 3 + Math.sin(x * 0.83) * 2.5) * swell(x, 0, VOICE_START))
export const voice = polyline(VOICE_START, WIDTH, 1.5, (x) => {
  const syllables = 0.45 + 0.55 * Math.abs(Math.sin((x - VOICE_START) * 0.049))
  return MID + Math.sin(x * 0.72) * (52 + 14 * Math.sin(x * 0.31)) * syllables * swell(x, VOICE_START, WIDTH)
})

export const samples = Array.from({ length: 12 }, (_, i) => {
  const half = 6 + 44 * Math.abs(Math.sin(i * 0.9 + 0.5)) * (1 - i / 18)
  return `M${8 + i * 11} ${MID - half}V${MID + half}`
})
/** Rows of words, as [start, end] pairs. */
export const words = [
  [48, [[158, 182], [194, 236], [248, 264]]],
  [MID, [[150, 194], [206, 224], [236, WIDTH]]],
  [112, [[158, 172], [184, 222], [234, 276]]],
].flatMap(([y, spans]) => (spans as number[][]).map(([from, to]) => `M${from} ${y}H${to}`))

const layerA: Point[] = [18, 49, 80, 111, 142].map(y => [96, y])
const layerB: Point[] = [18, 49, 80, 111, 142].map(y => [204, y])
const start: Point = [0, MID]
const end: Point = [WIDTH, MID]
const link = ([x1, y1]: Point, [x2, y2]: Point) => {
  const middle = (x1 + x2) / 2
  return `M${x1} ${y1}C${middle} ${y1} ${middle} ${y2} ${x2} ${y2}`
}
export const thoughts = [
  ...layerA.map(a => link(start, a)),
  ...layerA.flatMap(a => layerB.map(b => link(a, b))),
  ...layerB.map(b => link(b, end)),
]
export const chosenThought = link(start, layerA[1]!) + link(layerA[1]!, layerB[3]!) + link(layerB[3]!, end)
/** Zero-length strokes with round caps stay circular however wide the box is stretched. */
export const nodes = [...layerA, ...layerB].map(([x, y]) => `M${x} ${y}h0`)

export const speech = [1, 0.62, 0.3, -0.35].map(scale =>
  polyline(0, WIDTH, 3, x => MID + Math.sin(x * 0.063) * 62 * scale * swell(x, 0, WIDTH)))
