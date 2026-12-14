@group(0) @binding(0) var<storage,read> matrix:array<f32>;
@group(0) @binding(1) var<storage,read> offsets:array<i32>;
@group(0) @binding(2) var<storage,read> rhs:array<vec4f>;
@group(0) @binding(3) var<storage,read> g:array<vec4f>;
@group(0) @binding(4) var<storage,read_write> next_g:array<vec4f>;
@group(0) @binding(5) var<storage,read_write> u:array<vec4f>;

@compute @workgroup_size(128)
fn main(@builtin(global_invocation_id) id:vec3u){
 let i=id.x;
 let size=arrayLength(&u);
 if i>=size {return;}
 var x=rhs[i].xyz;
 for(var j=0u;j<arrayLength(&offsets);j++){
   // Boundary slots have zero weight. Keep even those reads in range.
   let row=u32(clamp(i32(i)+offsets[j],0,i32(size)-1));
   x+=matrix[j*size+i]*g[row].xyz;
 }
 x=clamp(x,vec3f(0),vec3f(1));
 let prev=u[i];
 let k=prev.w-1.0;
 next_g[i]=vec4f(x+(k/(k+3.0))*(x-prev.xyz),1);
 u[i]=vec4f(x,prev.w+1.0);
}
