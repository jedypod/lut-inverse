//! Vulkan-friendly GLSL source and std430-compatible packed parameters.
//! The caller supplies a `vec4 accessor(uint slot)` in its shader.
use crate::{Error, Stage, Transfer, Transform, curves::Kernel};

#[derive(Clone, Debug)]
pub struct Shader {
    pub source: String,
    pub params: Vec<[f32; 4]>,
}

#[derive(Clone, Debug)]
pub struct Options {
    pub prefix: String,
    pub accessor: String,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            prefix: "mucolor".into(),
            accessor: "mucolor_param".into(),
        }
    }
}

pub fn prepare(t: &Transform) -> Result<Shader, Error> {
    prepare_with_options(t, &Options::default())
}
pub fn prepare_with_options(t: &Transform, o: &Options) -> Result<Shader, Error> {
    if !identifier(&o.prefix) || !identifier(&o.accessor) {
        return Err(Error::Invalid(
            "GLSL prefix and accessor must be identifiers",
        ));
    }
    t.validate_f32()?;
    let mut params = Vec::<[f32; 4]>::new();
    let mut body = String::new();
    let mut helpers = String::new();
    for (i, s) in t.stages().iter().enumerate() {
        match s {
            Stage::Custom(_) => {
                return Err(Error::Unsupported {
                    index: i,
                    name: s.custom_name().unwrap_or("custom operation").to_owned(),
                });
            }
            Stage::Matrix(m) => {
                let slot = params.len();
                for [r, g, b] in m.0 {
                    params.push([r as f32, g as f32, b as f32, 0.]);
                }
                body.push_str(&format!("    rgb = vec3(dot({a}({slot}u).xyz, rgb), dot({a}({s1}u).xyz, rgb), dot({a}({s2}u).xyz, rgb));\n",a=o.accessor,s1=slot+1,s2=slot+2));
            }
            Stage::Encode(c) | Stage::Decode(c) => {
                let enc = matches!(s, Stage::Encode(_));
                let helper = format!("{}_stage_{i}", o.prefix);
                let a = &o.accessor;
                let slot = params.len();
                let code = match Kernel::<f32>::prepare(*c) {
                    Kernel::Hlg(peak, gamma) => {
                        params.push([peak, gamma, 0., 0.]);
                        body.push_str(&hlg_body(a, slot, enc, i));
                        continue;
                    }
                    Kernel::Special(Transfer::Linear) => continue,
                    Kernel::Special(t) => format!("return {};", special(t, enc)),
                    Kernel::Log(g, offset, bias, join) => {
                        params.push([g, offset, bias, 0.]);
                        let mut code = parametric(a, slot, join, enc, &mut params);
                        code.push_str(if enc {
                            "float v=x+p.y;\n    if(v<0.0) return uintBitsToFloat(0x7fc00000u);\n    if(v==0.0) return uintBitsToFloat(0xff800000u);\n    return p.x*log(v)+p.z;"
                        } else { "return exp((x-p.z)/p.x)-p.y;" });
                        code
                    }
                    Kernel::Power(p, offset, join) => {
                        params.push([p, offset, 0., 0.]);
                        let mut code = parametric(a, slot, join, enc, &mut params);
                        code.push_str(if enc {
                            "return x>0.0 ? (1.0+p.y)*pow(x,1.0/p.x)-p.y : 0.0;"
                        } else {
                            "return x>0.0 ? pow((x+p.y)/(1.0+p.y),p.x) : 0.0;"
                        });
                        code
                    }
                };
                helpers.push_str(&format!("float {helper}(float x) {{\n    {code}\n}}\n"));
                body.push_str(&format!(
                    "    rgb=vec3({helper}(rgb.r),{helper}(rgb.g),{helper}(rgb.b));\n"
                ));
            }
        }
    }
    let source = format!(
        "// mucolor GLSL interface v1\n{helpers}vec3 {}_apply(vec3 rgb) {{\n{body}    return rgb;\n}}\n",
        o.prefix
    );
    Ok(Shader { source, params })
}

fn parametric(
    a: &str,
    slot: usize,
    join: Option<[f32; 3]>,
    enc: bool,
    params: &mut Vec<[f32; 4]>,
) -> String {
    let mut code = format!("vec4 p={a}({slot}u);\n    ");
    if let Some([toe, y, slope]) = join {
        params.push([toe, y, slope, 0.]);
        code.push_str(&format!("vec4 j={a}({}u);\n    ", slot + 1));
        code.push_str(if enc {
            "if(x<=j.x) return j.z*(x-j.x)+j.y;\n    "
        } else {
            "if(x<=j.y) return (x-j.y)/j.z+j.x;\n    "
        });
    }
    code
}

fn identifier(s: &str) -> bool {
    let mut c = s.chars();
    matches!(c.next(),Some(x) if x=='_'||x.is_ascii_alphabetic())
        && c.all(|x| x == '_' || x.is_ascii_alphanumeric())
}
fn special(t: Transfer, e: bool) -> &'static str {
    match (t, e) {
        (Transfer::AcesCc, true) => {
            "(x<=0.0 ? (-6.28/17.52) : (x<pow(2.0,-15.0) ? (log2(pow(2.0,-16.0)+x/2.0)+9.72)/17.52 : (log2(x)+9.72)/17.52))"
        }
        (Transfer::AcesCc, false) => {
            "(x<=(9.72-15.0)/17.52 ? 2.0*(pow(2.0,x*17.52-9.72)-pow(2.0,-16.0)) : (x<(log2(65504.0)+9.72)/17.52 ? pow(2.0,x*17.52-9.72) : 65504.0))"
        }
        (Transfer::CanonClog2, true) => {
            "(x<0.0 ? -0.24136077*log(1.0-87.099375*x/0.9)/log(10.0)+0.092864125 : 0.24136077*log(87.099375*x/0.9+1.0)/log(10.0)+0.092864125)"
        }
        (Transfer::CanonClog2, false) => {
            "(x<0.092864125 ? -(pow(10.0,(0.092864125-x)/0.24136077)-1.0)/87.099375*0.9 : (pow(10.0,(x-0.092864125)/0.24136077)-1.0)/87.099375*0.9)"
        }
        (Transfer::CanonClog3, true) => {
            "(x/0.9 < -0.014 ? -0.36726845*log(1.0-14.98325*x/0.9)/log(10.0)+0.12783901 : (x/0.9<=0.014 ? 1.9754798*x/0.9+0.12512219 : 0.36726845*log(14.98325*x/0.9+1.0)/log(10.0)+0.12240537))"
        }
        (Transfer::CanonClog3, false) => {
            "(x<0.09746547 ? -(pow(10.0,(0.12783901-x)/0.36726845)-1.0)/14.98325*0.9 : (x<=0.15277891 ? (x-0.12512219)/1.9754798*0.9 : (pow(10.0,(x-0.12240537)/0.36726845)-1.0)/14.98325*0.9))"
        }
        (Transfer::NikonNlog, true) => {
            "(x>=0.328 ? log(x)*150.0/1023.0+619.0/1023.0 : sign(x+0.0075)*pow(abs(x+0.0075),1.0/3.0)*650.0/1023.0)"
        }
        (Transfer::NikonNlog, false) => {
            "(x>=452.0/1023.0 ? exp((x-619.0/1023.0)/(150.0/1023.0)) : sign(x)*pow(abs(x)/(650.0/1023.0),3.0)-0.0075)"
        }
        (Transfer::AppleLog, true) => {
            "(x>=0.01 ? 0.08550479*log2(x+0.00964052)+0.69336945 : (x>=-0.05641088 ? 47.28711236*pow(x+0.05641088,2.0) : 0.0))"
        }
        (Transfer::AppleLog, false) => {
            "(x>=47.28711236*pow(0.01+0.05641088,2.0) ? pow(2.0,(x-0.69336945)/0.08550479)-0.00964052 : (x>=0.0 ? sqrt(x/47.28711236)-0.05641088 : -0.05641088))"
        }
        (Transfer::SamsungLog, true) => {
            "(x < -0.05 ? 0.0 : (x<0.01 ? -0.20942*log(0.016904-x)/log(10.0)-0.24597 : 0.258984868*log(x+0.0003645)/log(10.0)+0.720504856))"
        }
        (Transfer::SamsungLog, false) => {
            "(x<0.0 ? -0.05 : (x<0.206561909 ? -pow(10.0,(x+0.24597)/-0.20942)+0.016904 : pow(10.0,(x-0.720504856)/0.258984868)-0.0003645))"
        }
        (Transfer::XiaomiLog, true) => {
            "(x < -0.09023729 ? 0.0 : (x<0.01974185 ? 18.10531998*pow(x+0.09023729,2.0) : 0.09271529*log2(x+0.01384578)+0.67291850))"
        }
        (Transfer::XiaomiLog, false) => {
            "(x<0.0 ? -0.09023729 : (x<18.10531998*pow(0.01974185+0.09023729,2.0) ? sqrt(x/18.10531998)-0.09023729 : pow(2.0,(x-0.67291850)/0.09271529)-0.01384578))"
        }
        (Transfer::Pq, true) => {
            "(x<=0.0 ? 0.0 : pow((0.8359375+18.8515625*pow(x/100.0,0.1593017578125))/(1.0+18.6875*pow(x/100.0,0.1593017578125)),78.84375))"
        }
        (Transfer::Pq, false) => {
            "(x<=0.0 ? 0.0 : 100.0*pow(max(pow(x,1.0/78.84375)-0.8359375,0.0)/(18.8515625-18.6875*pow(x,1.0/78.84375)),1.0/0.1593017578125))"
        }
        _ => unreachable!("parametric stages handled before special curves"),
    }
}

fn hlg_body(a: &str, s: usize, enc: bool, i: usize) -> String {
    if enc {
        format!(
            "    vec3 f{i}=max(rgb,vec3(0.0))*100.0/{a}({s}u).x; float yy{i}=dot(f{i},vec3(0.2627,0.6780,0.0593)); float ss{i}=yy{i}>0.0?pow(yy{i},(1.0-{a}({s}u).y)/{a}({s}u).y):0.0; vec3 ee{i}=f{i}*ss{i}; rgb=mix(0.17883277*log(max(12.0*ee{i}-0.28466892,vec3(1e-30)))+0.5-0.17883277*log(0.71533108),sqrt(3.0*ee{i}),lessThanEqual(ee{i},vec3(1.0/12.0)));\n",
            a = a,
            s = s,
            i = i
        )
    } else {
        format!(
            "    vec3 ee{i}=mix((exp((max(rgb,vec3(0.0))-0.55991073)/0.17883277)+0.28466892)/12.0,max(rgb,vec3(0.0))*max(rgb,vec3(0.0))/3.0,lessThanEqual(max(rgb,vec3(0.0)),vec3(0.5))); float yy{i}=dot(ee{i},vec3(0.2627,0.6780,0.0593)); float ss{i}=yy{i}>0.0?{a}({s}u).x/100.0*pow(yy{i},{a}({s}u).y-1.0):0.0; rgb=ee{i}*ss{i};\n",
            a = a,
            s = s,
            i = i
        )
    }
}
