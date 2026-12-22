export function saveProfile(client,fields) {
  if(Object.keys(fields).some(k=>!["displayName","bio"].includes(k)) || !fields.displayName?.trim())
    throw Error("Only profile fields are editable");
  return client.create("Profile",client.userId,{displayName:fields.displayName.trim(),bio:fields.bio??""});
}
export const shareProfile=client=>client.invite("Profile",client.userId,"read");
