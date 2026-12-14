@group(0) @binding(0) var<storage,read> nodes:array<vec4f>;
@group(0) @binding(1) var<storage,read> vertices:array<vec4u>;
@group(0) @binding(2) var<storage,read> weights:array<vec4f>;
@group(0) @binding(3) var<storage,read> targets:array<vec4f>;
@group(0) @binding(4) var<storage,read_write> error:array<vec4f>;
@group(0) @binding(5) var<storage,read_write> deriv:array<vec4f>;
@compute @workgroup_size(128)
fn main(@builtin(global_invocation_id) id:vec3u){
 let i=id.x;
 if i>=arrayLength(&vertices){return;}
 let v=vertices[i];
 let w=weights[i];
 var y:vec3f;
 if spline {y=cubic_value(v.xyz,w.xyz,v.w);}else{y=nodes[v.x].xyz*w.x+nodes[v.y].xyz*w.y+nodes[v.z].xyz*w.z+nodes[v.w].xyz*w.w;}
 let t=targets[i];
 let b=0.08001049472089802;
 let c=0.00487980885981322;
 let z=(y-0.075)/b;
 let q=exp(z)*c;
 let linear=select(c*z,q-c,z>=vec3f(0));
 error[i]=vec4f(linear*t.w-t.xyz,0);
 // Derivative with respect to code divided by b, including the linear toe.
 deriv[i]=vec4f(max(q,vec3f(c))*t.w,0);
}
