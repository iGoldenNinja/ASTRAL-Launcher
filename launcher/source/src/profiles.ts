// The options change only the listed graphics settings in this copy.
const defaultPicture = {
  upscaler: 'dlss', upscaler_mode: 'native', frame_generation: '4x', frame_generator: 'dlss',
  reflex: 'boost', frame_rate: '60', draw_scale: 'default', traffic_density: 'default', crowd_density: 'default',
}
export const profiles: Record<string, {name:string; options:Record<string,string>}> = {
  original: { name:'1.0 original', options:defaultPicture },
  quality: { name:'Full distance', options:{ ...defaultPicture, upscaler_mode:'quality', frame_generation:'2x' } },
  tuned: { name:'1.1 tuned', options:{ ...defaultPicture, upscaler_mode:'quality', frame_generation:'2x',
    draw_scale:'70%', traffic_density:'75%', crowd_density:'75%' } },
}
export function matchesProfile(profile:string, get:(key:string)=>string):boolean {
  if (!Object.hasOwn(profiles, profile)) return false
  return Object.entries(profiles[profile].options).every(([key,value])=>get(key)===value)
}
