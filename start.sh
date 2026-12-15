docker stop 9road
docker rm 9road
docker build -t 9road .
docker run -d --name 9road -p 20228:20228 --env-file .env -v 9road-data:/app/data 9road
