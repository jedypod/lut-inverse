// Uniform cubic basis. Clamp indices, not coefficients, at grid boundaries.
fn cubic_weights(t:f32)->vec4f{
 let u=1.0-t;
 return vec4f(u*u*u,4.0-6.0*t*t+3.0*t*t*t,4.0-6.0*u*u+3.0*u*u*u,t*t*t)/6.0;
}
fn indices(x:u32,n:u32)->vec4u{
 return min(vec4u(n-1u),vec4u(max(1u,x)-1u,x,x+1u,x+2u));
}
fn cubic_value(j:vec3u,t:vec3f,n:u32)->vec3f{
 let x=indices(j.x,n);
 let y=indices(j.y,n)*n;
 let z=indices(j.z,n)*n*n;
 let a=cubic_weights(t.x);
 let b=cubic_weights(t.y);
 let c=cubic_weights(t.z);
 var value=vec3f(0);
 for(var k=0u;k<4u;k++){
   var plane=vec3f(0);
   for(var r=0u;r<4u;r++){
     let p=y[r]+z[k];
     let left=a.x*nodes[p+x.x].xyz+a.y*nodes[p+x.y].xyz;
     let right=a.z*nodes[p+x.z].xyz+a.w*nodes[p+x.w].xyz;
     plane+=b[r]*(left+right);
   }
   value+=c[k]*plane;
 }
 return value;
}
