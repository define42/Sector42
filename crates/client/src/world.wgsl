struct Camera {
    view_proj: mat4x4f,
    inv_view_proj: mat4x4f,
    eye_time: vec4f,
    // xyz = centre, w = active
    cores: array<vec4f,3>,
    // x = imported, y = linear output, z = combat, w = weapon flash
    flags: vec4f,
    shots: array<vec4f,8>,
}
@group(0) @binding(0) var<uniform> camera: Camera;
@group(0) @binding(1) var tiles: texture_2d_array<f32>;
@group(0) @binding(2) var point_sampler: sampler;

@group(0) @binding(3) var atlas: texture_2d<f32>;
@group(0) @binding(4) var linear_sampler: sampler;

fn output_color(rgb: vec3f) -> vec4f {
    let c = clamp(rgb,vec3f(0.),vec3f(1.));
    return vec4f(select(c,pow(c,vec3f(2.2)),camera.flags.y>0.),1.);
}

struct Pixel {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) color: vec3f,
    @location(2) material: vec3f,
    @location(3) world: vec3f,
    @location(4) light_uv: vec2f,
}

@vertex
fn vertex(@location(0) pos: vec3f, @location(1) uv: vec2f,
    @location(2) color: vec3f, @location(3) material: vec3f, @location(4) light_uv: vec2f) -> Pixel {
    var p = pos;
    var tint = color;
    if material.z <= -6. {
        let shot=camera.shots[u32(-material.z)-6u];
        p=shot.xyz+pos*select(1.,4.*(5.5-shot.w),shot.w>=4.);
        tint=vec3f(1.,0.46,0.07);
        if shot.w==2. {tint=vec3f(0.2,0.72,1.);}
        if shot.w==3. {tint=vec3f(0.34,1.,0.38);}
        if shot.w==0. {p=vec3f(0.);}
    } else if material.z == -5. {
        let r = camera.cores[0].xyz;
        let m = camera.cores[1];
        let f = normalize(vec3f(camera.eye_time.x-r.x+0.00001,0.,camera.eye_time.z-r.z));
        p = r + vec3f(f.z,0.,-f.x)*pos.x + vec3f(0.,pos.y,0.) + f*pos.z;
        tint *= 1.36 + m.z*11. + m.y*max(pos.z,0.)*4.;
    } else if material.z == -4. {
        let rival = camera.cores[0];
        let motion = camera.cores[1];
        let to_eye = camera.eye_time.xyz - rival.xyz;
        let f = normalize(vec3f(to_eye.x+0.00001,0.,to_eye.z));
        let right = vec3f(f.z,0.,-f.x);
        let swing = sin(motion.x) * sign(pos.x) * max(0.,-pos.y-0.82);
        let lift = max(swing,0.)*0.25;
        p = rival.xyz + right*pos.x + vec3f(0.,pos.y+lift,0.) + f*(pos.z+swing*0.45);
        tint += vec3f(0.9,0.5,0.31)*motion.z*7.;
        if pos.z>0.8 {tint += vec3f(1.,0.94,0.65)*motion.y*9.;}
        if camera.flags.z != 2. || rival.w == 0. { p=vec3f(0.); }
    } else if material.z < 0. {
        let drone = camera.cores[u32(-material.z)-1u];
        let to_eye = camera.eye_time.xyz - drone.xyz;
        let f = normalize(vec3f(to_eye.x+0.00001,0.,to_eye.z));
        let right = vec3f(f.z,0.,-f.x);
        p = drone.xyz + right*pos.x + vec3f(0.,pos.y,0.) + f*pos.z;
        if drone.w > 2.5 { tint = vec3f(0.9,1.,1.); }
        else if drone.w > 1.5 { tint += vec3f(0.85,0.12,0.02); }
        if camera.flags.z != 1. || drone.w == 0. { p = vec3f(0.); }
    } else if material.z > 0. {
        let core = camera.cores[u32(material.z)-1u];
        let t = camera.eye_time.w * 1.8;
        let xz = mat2x2f(cos(t),sin(t),-sin(t),cos(t)) * pos.xz;
        p = core.xyz + vec3f(xz.x,pos.y+sin(t*1.6)*0.1,xz.y)*core.w*(1.-min(1.,camera.flags.z));
    }
    return Pixel(camera.view_proj * vec4f(p,1.),uv,tint,material,p,light_uv);
}

@vertex
fn pickup_vertex(@location(0) pos: vec3f, @location(1) uv: vec2f,
    @location(2) color: vec3f, @location(3) material: vec3f,
    @location(4) light_uv: vec2f, @location(5) center: vec3f) -> Pixel {
    let a = camera.eye_time.w * 1.65 + center.x;
    let xz = mat2x2f(cos(a),sin(a),-sin(a),cos(a))*pos.xz;
    let p = center + vec3f(xz.x,pos.y+0.22+sin(a*2.0)*0.12,xz.y);
    return Pixel(camera.view_proj * vec4f(p,1.),uv,color,vec3f(material.xy,-14.),p,light_uv);
}

fn weapon_effect(v:Pixel,texel:vec4f,code:f32) -> vec4f {
// Skip the additive glass overlay so the coil underneath stays visible.
    let effect = round(code);
    if effect==4. || (effect==2. && texel.a<0.5) { discard; }
    if effect==3. {
        let scroll=vec2f(camera.eye_time.w,0.);
        let coil=textureSampleLevel(tiles,point_sampler,v.uv-scroll,i32(v.material.x+0.5),0.);
        let spark=textureSampleLevel(tiles,point_sampler,v.uv-scroll*2.,i32(v.material.x+0.5),0.);
        return output_color(vec3f(0.13,0.68,1.)*(0.5+coil.r+spark.r));
    }
    if effect==5. {
        if texel.r<0.15 { discard; }
        return output_color(texel.rgb*1.6);
    }
    let tube=textureSampleLevel(tiles,point_sampler,v.uv-vec2f(0.04*camera.eye_time.w,0.),i32(v.material.x+0.5),0.);
    return output_color(tube.rgb*1.35+vec3f(0.,0.16,0.12));
}

const mist = vec3f(0.87,0.42,0.48);

@fragment
fn pixel(v:Pixel) -> @location(0) vec4f {
    let p = v.world;
    let offset = p-camera.eye_time.xyz;
    let dist = length(offset);
    let sample_color = textureSample(tiles, point_sampler, v.uv, i32(v.material.x+0.5));
    let texel=sample_color.rgb;
    if (v.material.z == -14. || v.material.z == -5.) && v.material.y>1.5 {
        return weapon_effect(v,sample_color,v.material.y);
    }
    if v.material.z == -14. {return output_color((texel*1.25+vec3f(0.44))*v.color);}
    if v.material.z == -5. {return output_color(texel*v.color + vec3f(0.08,0.03,0.025));}
    if v.material.z < 0. {return output_color(v.color);}
    var c = v.color * texel;
    if camera.flags.x > 0.5 {
        let sample_rgb = textureSampleLevel(atlas,linear_sampler,v.light_uv/vec2f(textureDimensions(atlas)),0.).rgb;
        let light = select(sample_rgb.rrr, sample_rgb,camera.flags.x>1.5);
        c *= vec3f(0.33,0.36,0.48) + vec3f(1.05,1.,0.88)*sqrt(light);
        c = mix(c,vec3f(0.075,0.092,0.16),smoothstep(8.,85.,dist)*0.77);
    }
    c += camera.flags.w*vec3f(0.07,0.44,0.7)*max(0.,1.-dist*0.16);
    if camera.flags.x < 0.5 {
        // Warm light reflecting off the horizon, cool shadows in the lower decks.
        let falloff = exp(-0.027*max(0.,dist-9.));
        let fog = mix(vec3f(0.24,0.14,0.34),mist,smoothstep(-10.,10.,p.y));
        c *= mix(vec3f(0.51,0.45,0.73),vec3f(1.),smoothstep(-2.,1.4,p.y))*(1.-v.material.y)+v.material.y;
        let path = abs(abs(p.x)-1.52);
        let strip = max(0.,1.-path*1.65) * max(0.,1.-abs(p.y)*3.);
        if p.z > -3. && p.z < 12.5 { c += vec3f(0.34,0.116,0.038)*strip*strip; }
        c = mix(fog,c,falloff);
        for (var i=0u;i<3u && camera.flags.z<1.5;i++) {
            let core = camera.cores[i];
            let to_core = core.xyz-camera.eye_time.xyz;
            let near = clamp(dot(to_core,offset/dist),0.,dist);
            let d = length(to_core-offset*(near/dist));
            let halo = max(0.,1.-d*0.68);
            c += mix(vec3f(0.0,0.45,0.67),vec3f(0.66,0.08,0.01),camera.flags.z)*halo*halo*halo*core.w;
            let pool = max(0.,1.-distance(p,core.xyz-vec3f(0.,1.28,0.))*0.56);
            c += vec3f(0.0,0.43,0.61)*pool*pool*core.w*(1.-min(1.,camera.flags.z));
        }
    }
    return output_color(c);
}

// The weapon stays in camera space. The row lengths of the world projection
// give the viewport aspect even while the player turns or looks straight up.
@vertex
fn weapon_vertex(@location(0) pos: vec3f, @location(1) uv: vec2f,
    @location(2) color: vec3f, @location(3) material: vec3f) -> Pixel {
    let m = camera.view_proj;
    let aspect = length(vec3f(m[0].y,m[1].y,m[2].y)) / length(vec3f(m[0].x,m[1].x,m[2].x));
    let flash = clamp(camera.flags.w,0.,1.);
    if material.z>0. {
        let depth=pos.z-flash*0.9;
        let y=pos.y+0.07*sin(camera.eye_time.w*2.7)+flash*pos.z*0.034;
        let fit=min(1.,aspect/1.35);
        let xy=vec2f((pos.x+1.6-depth*0.055)/aspect,y)*1.52*fit-vec2f(0.,0.9*(1.-fit)*depth);
        return Pixel(vec4f(xy,depth-1.,depth),uv,color,material,pos,vec2f(0.));
    }
    let pitch = 0.055 + flash*0.092;
    let vertical = pos.y*cos(pitch) + pos.z*sin(pitch);
    let forward = pos.z*cos(pitch) - pos.y*sin(pitch);
    // Offset to the right, sighted slightly inward toward the crosshair.
    let side = pos.x*cos(0.14) - forward*sin(0.14);
    let depth = 0.52 + pos.x*sin(0.14) + forward*cos(0.14) - flash*0.052;
    let x = side + mix(0.23,0.34,smoothstep(0.65,1.55,aspect));
    let y = vertical - 0.20 + 0.004*sin(camera.eye_time.w*2.7);
    // Letterbox toward the bottom on portrait screens without stretching.
    let fit = min(1.,aspect/1.22);
    let xy = vec2f(x/aspect,y)*1.5*fit - vec2f(0.,0.87*(1.-fit)*depth);
    let clip = vec4f(xy,depth-0.05,depth);
    return Pixel(clip,uv,color,material,pos,vec2f(0.));
}

@fragment
fn weapon_pixel(v:Pixel) -> @location(0) vec4f {
    let texel = textureSample(tiles,point_sampler,v.uv,i32(v.material.x+0.5));
    if v.material.z>1.5 {return weapon_effect(v,texel,v.material.z);}
    let front = v.material.y;
    let light = vec3f(0.98,1.,1.09)*v.color + vec3f(0.08,0.055,0.04);
    let flare = min(1.,camera.flags.w)*(0.12 + 1.65*front*front*front);
    return output_color(texel.rgb*light + vec3f(0.28,0.8,1.)*flare);
}

struct Sky {
    @builtin(position) clip: vec4f,
    @location(0) ray: vec3f,
}

@vertex
fn sky_vertex(@builtin(vertex_index) i: u32) -> Sky {
    let p = vec2f(f32((i<<1u)&2u),f32(i&2u))*2.-1.;
    let far = camera.inv_view_proj*vec4f(p,0.5,1.);
    return Sky(vec4f(p,1.,1.),far.xyz/far.w-camera.eye_time.xyz);
}

fn hash(p:vec2f) -> f32 {
    let a = fract(vec3f(p.xyx)*vec3f(0.1031,0.1030,0.0973));
    let b = a + dot(a,a.yzx+33.33);
    return fract((b.x+b.y)*b.z);
}

fn noise(p:vec2f) -> f32 {
    let q = floor(p);
    let a = smoothstep(vec2f(0.),vec2f(1.),fract(p));
    return mix(mix(hash(q),hash(q+vec2f(1.,0.)),a.x),
               mix(hash(q+vec2f(0.,1.)),hash(q+vec2f(1.)),a.x),a.y);
}

// A procedural dusk sky. All features are fixed in world space.
@fragment
fn sky_pixel(v:Sky) -> @location(0) vec4f {
    let r = normalize(v.ray);
    if camera.flags.x > 0. {return output_color(vec3f(0.07,0.09,0.16));}
    let h = r.y;
    var c = mix(vec3f(1.1,0.55,0.28),vec3f(0.74,0.26,0.48),smoothstep(0.05,0.39,h));
    c = mix(c,vec3f(0.12,0.09,0.32),smoothstep(0.24,0.74,h));
    c = mix(vec3f(0.27,0.14,0.36),c,smoothstep(-0.28,0.12,h));
    let uv = r.xy / (abs(r.z)+0.01);
    let star = hash(floor(uv*380.));
    c += smoothstep(0.28,0.6,h)*step(0.997,star)*vec3f(0.48,0.48,0.65);
    let axis = normalize(vec3f(0.34,0.415,-1.));
    let delta = r-axis;
    let d = length(delta);
    let slope = dot(delta,vec3f(-0.34,0.941,0.));
    c += vec3f(0.43,0.16,0.03)*exp(-5.*d);
    // Planet bands and a fine backlit limb.
    let radius = 0.168;
    if d < radius {
        let y = slope - 0.038*sqrt(1.-d*d/(radius*radius));
        let bands = noise(vec2f(y*51.,3.))+0.32*noise(vec2f(y*237.,4.));
        let body = mix(vec3f(1.,0.5,0.26),vec3f(1.,0.96,0.72),smoothstep(-0.14,0.16,y+0.064*bands));
        c = mix(c,body,0.88);
        c += vec3f(0.1,0.22,0.22)*smoothstep(0.16,radius,d);
    }
    if distance(r,normalize(vec3f(-0.146,0.53,-1.))) < 0.026 {
        c = vec3f(1.,0.81,0.67);
    }
    let clouds = floor(vec2f(r.x+r.z*0.58,h)*360.)/360.*vec2f(5.,33.);
    let n = noise(clouds)+0.40*noise(clouds*3.)+0.18*noise(clouds*9.);
    let density = clamp(1.1-abs(h-0.31)*3.2,0.,1.);
    c = mix(c,vec3f(1.,0.65,0.46),smoothstep(0.86,1.3,n)*density*0.83);
    return output_color(c);
}
